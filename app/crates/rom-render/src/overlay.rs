// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Geometry for the world overlays: selection rings and outlines, order markers and the building placement footprint. Plain lines and triangles in
//! world space, built from snapshots; the scene draws them after the entities. They stand on
//! any [`Footing`], a flat map or a sphere, so rings, outlines and the placement grid follow
//! the curvature.

use crate::entities::{EntityView, FlatGround, Footing, building_height, owner_color, unit_width};
use crate::hud::{HudSnapshot, MarkerKind};

mod effects;
mod fields;
mod shields;
mod stellarators;

pub use stellarators::{LensTri, StellaratorInView};

/// A coloured line segment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line3 {
    /// Start `[east, up, south]`.
    pub a: [f32; 3],
    /// End.
    pub b: [f32; 3],
    /// RGBA.
    pub colour: [u8; 4],
}

/// A coloured triangle; both windings are drawn so it is visible from either side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tri3 {
    /// Corners `[east, up, south]`.
    pub v: [[f32; 3]; 3],
    /// RGBA.
    pub colour: [u8; 4],
}

/// Lines and triangles of one frame.
#[derive(Clone, Debug, Default)]
pub struct OverlayGeometry {
    /// Rings, outlines, marker strokes.
    pub lines: Vec<Line3>,
    /// The placement fill and other flat shapes.
    pub tris: Vec<Tri3>,
    /// See-through surfaces drawn after everything else in the overlay without writing depth,
    /// so what is inside shows: the shield domes (task 157).
    pub glass: Vec<Tri3>,
    /// Light added over what is behind, without writing depth: a stellarator's lit sections
    /// (task 235).
    pub glow: Vec<Tri3>,
    /// Lenses the scene draws by bending what lies behind them: an open stellarator link
    /// (task 235).
    pub lens: Vec<LensTri>,
    /// The stellarators at work those come from, for the extension (task 235).
    pub stellarators: Vec<StellaratorInView>,
}

const RING_SEGMENTS: usize = 28;
/// Width of the band round a capital, in tiles.
const CAPITAL_BAND: f32 = 0.35;
const LIFT: f32 = 0.07;
const MARKER_TICKS: f32 = 10.0;
const GREEN: [u8; 4] = [70, 230, 90, 255];
const RED: [u8; 4] = [240, 60, 50, 255];
const CYAN: [u8; 4] = [63, 208, 255, 255];
const AMBER: [u8; 4] = [240, 176, 48, 255];

fn rgba(c: [f32; 3]) -> [u8; 4] {
    [
        (c[0] * 255.0) as u8,
        (c[1] * 255.0) as u8,
        (c[2] * 255.0) as u8,
        255,
    ]
}

/// A place on a face that offsets are measured from.
#[derive(Clone, Copy)]
struct Origin<'a> {
    ground: &'a dyn Footing,
    face: u8,
    x: f32,
    y: f32,
    altitude: f32,
}

impl Origin<'_> {
    /// The point `lift` above the ground at the offset (`dx`, `dy`) tiles from the origin.
    fn at(&self, dx: f32, dy: f32, lift: f32) -> [f32; 3] {
        if self.altitude > 0.0 {
            self.ground
                .datum_point(self.face, self.x, self.y, (dx, dy), lift + self.altitude)
        } else {
            self.ground.point(self.face, self.x, self.y, (dx, dy), lift)
        }
    }
}

impl OverlayGeometry {
    fn line(&mut self, a: [f32; 3], b: [f32; 3], colour: [u8; 4]) {
        self.lines.push(Line3 { a, b, colour });
    }

    fn tri(&mut self, v: [[f32; 3]; 3], colour: [u8; 4]) {
        self.tris.push(Tri3 { v, colour });
    }

    fn quad(&mut self, v: [[f32; 3]; 4], colour: [u8; 4]) {
        self.tri([v[0], v[1], v[2]], colour);
        self.tri([v[0], v[2], v[3]], colour);
    }

    fn ring(&mut self, o: Origin, radius: f32, colour: [u8; 4]) {
        let at = |i: usize| {
            let angle = i as f32 / RING_SEGMENTS as f32 * std::f32::consts::TAU;
            o.at(radius * angle.cos(), radius * angle.sin(), LIFT)
        };
        for i in 0..RING_SEGMENTS {
            self.line(at(i), at((i + 1) % RING_SEGMENTS), colour);
        }
    }

    /// Four corner brackets round a rectangle on the ground: the hover outline of a building.
    fn brackets(&mut self, o: Origin, min: (f32, f32), max: (f32, f32), colour: [u8; 4]) {
        let arm = ((max.0 - min.0).min(max.1 - min.1) * 0.3).max(0.25);
        for (cx, cy, sx, sy) in [
            (min.0, min.1, 1.0, 1.0),
            (max.0, min.1, -1.0, 1.0),
            (max.0, max.1, -1.0, -1.0),
            (min.0, max.1, 1.0, -1.0),
        ] {
            let corner = o.at(cx, cy, LIFT);
            self.line(corner, o.at(cx + sx * arm, cy, LIFT), colour);
            self.line(corner, o.at(cx, cy + sy * arm, LIFT), colour);
        }
    }

    /// A band `width` tiles wide round the origin with a line along each edge, so it shows as
    /// a band near and a line far: the ring round a capital (task 131).
    fn band(&mut self, o: Origin, radius: f32, width: f32, colour: [u8; 4]) {
        let count = ((radius * std::f32::consts::TAU).ceil() as usize).max(48);
        let (inner, outer) = (radius - width / 2.0, radius + width / 2.0);
        let mut fill = colour;
        fill[3] = (u16::from(colour[3]) * 3 / 4) as u8;
        for i in 0..count {
            let a = i as f32 / count as f32 * std::f32::consts::TAU;
            let b = (i + 1) as f32 / count as f32 * std::f32::consts::TAU;
            let at = |r: f32, t: f32| o.at(r * t.cos(), r * t.sin(), LIFT + 0.02);
            self.quad(
                [at(inner, a), at(outer, a), at(outer, b), at(inner, b)],
                fill,
            );
            self.line(at(inner, a), at(inner, b), colour);
            self.line(at(outer, a), at(outer, b), colour);
        }
    }

    fn dashed_ring(&mut self, o: Origin, radius: f32, colour: [u8; 4]) {
        let count = ((radius * std::f32::consts::TAU * 2.0).ceil() as usize).max(64);
        for i in (0..count).step_by(2) {
            let a = i as f32 / count as f32 * std::f32::consts::TAU;
            let b = (i + 1) as f32 / count as f32 * std::f32::consts::TAU;
            self.line(
                o.at(radius * a.cos(), radius * a.sin(), LIFT),
                o.at(radius * b.cos(), radius * b.sin(), LIFT),
                colour,
            );
        }
    }

    /// A building's outline as a translucent box over its footprint, turned `turn` degrees
    /// clockwise (task 165); a line piece is stretched along its x on a diagonal as its model is,
    /// any other building keeps its true size (task 177).
    fn building_ghost(
        &mut self,
        o: Origin,
        view: &EntityView,
        contour: [u8; 4],
        dashed: bool,
        turn: f32,
    ) {
        let w = f32::from(view.footprint.0.max(1)) / 2.0;
        let h = f32::from(view.footprint.1.max(1)) / 2.0;
        let height = building_height(view);
        let mut tint = rgba(owner_color(view.owner));
        tint[3] = 48;
        let (sin, cos) = turn.to_radians().sin_cos();
        let stretch = crate::scene::diagonal_stretch(turn, view.line_piece);
        let at = |x: f32, y: f32, lift: f32| {
            let x = x * stretch;
            o.at(x * cos - y * sin, x * sin + y * cos, lift)
        };
        let corners = [(-w, -h), (w, -h), (w, h), (-w, h)];
        for edge in 0..4 {
            let (a, b) = (corners[edge], corners[(edge + 1) % 4]);
            let length = (b.0 - a.0).hypot(b.1 - a.1);
            let steps = (length * 4.0).ceil().max(1.0) as usize;
            let normal = (-(b.1 - a.1) / length * 0.055, (b.0 - a.0) / length * 0.055);
            for i in 0..steps {
                let point = |t: f32| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
                let (a, b) = (
                    point(i as f32 / steps as f32),
                    point((i + 1) as f32 / steps as f32),
                );
                self.quad(
                    [
                        at(a.0, a.1, LIFT),
                        at(b.0, b.1, LIFT),
                        at(b.0, b.1, height),
                        at(a.0, a.1, height),
                    ],
                    tint,
                );
                if !dashed || i % 2 == 0 {
                    self.quad(
                        [
                            at(a.0 - normal.0, a.1 - normal.1, LIFT + 0.04),
                            at(b.0 - normal.0, b.1 - normal.1, LIFT + 0.04),
                            at(b.0 + normal.0, b.1 + normal.1, LIFT + 0.04),
                            at(a.0 + normal.0, a.1 + normal.1, LIFT + 0.04),
                        ],
                        contour,
                    );
                }
                self.line(at(a.0, a.1, height), at(b.0, b.1, height), tint);
            }
            self.line(at(a.0, a.1, LIFT), at(a.0, a.1, height), tint);
        }
        // Tile-sized roof panels follow the same ground samples as the footprint.
        for y in 0..view.footprint.1.max(1) {
            for x in 0..view.footprint.0.max(1) {
                let (x, y) = (-w + f32::from(x), -h + f32::from(y));
                self.quad(
                    [
                        at(x, y, height),
                        at(x + 1.0, y, height),
                        at(x + 1.0, y + 1.0, height),
                        at(x, y + 1.0, height),
                    ],
                    tint,
                );
            }
        }
        // A turned building shows which way it faces: an arrow on its roof towards its front.
        if turn != 0.0 {
            let tip = (w * 0.9, 0.0);
            let base = (w * 0.9 - (2.0 * h).min(2.0 * w) * 0.35, 0.0);
            let side = h.min(w) * 0.35;
            self.tri(
                [
                    at(tip.0, tip.1, height + 0.05),
                    at(base.0, -side, height + 0.05),
                    at(base.0, side, height + 0.05),
                ],
                contour,
            );
        }
    }

    /// A rectangle outline on the ground, sampled every tile so it follows slopes and curvature.
    fn rect_outline(&mut self, o: Origin, min: (f32, f32), max: (f32, f32), colour: [u8; 4]) {
        let steps = |a: f32, b: f32| ((b - a).abs().ceil() as usize).max(1);
        let (nx, ny) = (steps(min.0, max.0), steps(min.1, max.1));
        let count = 2 * (nx + ny);
        let point = |k: usize| {
            let k = k % count;
            let (x, y) = if k < nx {
                (min.0 + (max.0 - min.0) * k as f32 / nx as f32, min.1)
            } else if k < nx + ny {
                (max.0, min.1 + (max.1 - min.1) * (k - nx) as f32 / ny as f32)
            } else if k < 2 * nx + ny {
                (
                    max.0 - (max.0 - min.0) * (k - nx - ny) as f32 / nx as f32,
                    max.1,
                )
            } else {
                (
                    min.0,
                    max.1 - (max.1 - min.1) * (k - 2 * nx - ny) as f32 / ny as f32,
                )
            };
            o.at(x, y, LIFT)
        };
        for k in 0..count {
            self.line(point(k), point(k + 1), colour);
        }
    }
}

/// Adds the pointer's marks to a frame's overlay (task 151): the hovered entity's outline in its
/// side's lighter hover tint, a ring a little outside the selection ring and one line thicker
/// (corner brackets beyond the outline of a building), and the flashing ring of an order's target. Sized to the entity as drawn,
/// ships held at their floor above the planet included. Allocates nothing.
pub(crate) fn pointer_marks(
    views: &[EntityView],
    ground: &dyn Footing,
    marks: &crate::pointer::PointerMarks,
    out: &mut OverlayGeometry,
) {
    let rings = marks
        .hover
        .iter()
        .map(|&(id, colour)| (id, colour, false))
        .chain(marks.flashes.iter().map(|&(id, colour)| (id, colour, true)));
    for (id, colour, flash) in rings {
        let Ok(index) = views.binary_search_by_key(&id, |v| v.id) else {
            continue;
        };
        let view = &views[index];
        let origin = Origin {
            ground,
            face: view.face,
            x: view.x,
            y: view.y,
            altitude: view.altitude,
        };
        if view.building {
            let (w, h) = (
                f32::from(view.footprint.0.max(1)) / 2.0,
                f32::from(view.footprint.1.max(1)) / 2.0,
            );
            if flash {
                for pad in [0.3, 0.38, 0.46] {
                    out.rect_outline(origin, (-w - pad, -h - pad), (w + pad, h + pad), colour);
                }
            } else {
                for pad in [0.3, 0.36, 0.42] {
                    out.brackets(origin, (-w - pad, -h - pad), (w + pad, h + pad), colour);
                }
            }
        } else {
            let radius = unit_width(view) * 0.75 + if flash { 0.3 } else { 0.18 };
            let extras: &[f32] = if flash {
                &[0.0, 0.05, 0.1, 0.15]
            } else {
                // One line more than the selection ring, in a lighter tint: the two read apart
                // even when both are the same side's colour.
                &[0.0, 0.035, 0.07, 0.105]
            };
            for extra in extras {
                out.ring(origin, radius + extra, colour);
            }
        }
    }
}

/// Builds the overlay geometry for one frame on a flat map. `camera_yaw` (radians) turns beams to
/// the camera.
pub fn build_overlays(
    views: &[EntityView],
    ground: &dyn Fn(f32, f32) -> f32,
    hud: &HudSnapshot,
    camera_yaw: f32,
    out: &mut OverlayGeometry,
) {
    build_overlays_on(
        views,
        &FlatGround(ground),
        [camera_yaw.cos(), 0.0, -camera_yaw.sin()],
        hud,
        out,
    );
}

/// Builds the overlay geometry for one frame on any ground; `right` is the camera's right
/// vector, which turns the bombardment beams to the viewer.
pub fn build_overlays_on(
    views: &[EntityView],
    ground: &dyn Footing,
    right: [f32; 3],
    hud: &HudSnapshot,
    out: &mut OverlayGeometry,
) {
    out.lines.clear();
    out.tris.clear();
    out.glass.clear();
    out.glow.clear();
    out.lens.clear();
    out.stellarators.clear();
    let gold = [250, 214, 41, 255];
    // Patrols: a dashed cyan path, all the way round the planet for a ship in orbit.
    for patrol in &hud.patrols {
        let span = patrol.span_milli as f32 / 1000.0;
        let drawn = views
            .binary_search_by_key(&patrol.entity, |v| v.id)
            .ok()
            .map(|i| views[i].altitude)
            .filter(|a| *a > 0.0 && patrol.lift_milli > 0);
        let lift = drawn.unwrap_or(patrol.lift_milli as f32 / 1000.0).max(LIFT);
        let steps = ((span * 48.0).ceil() as usize).clamp(8, 512);
        let colour = patrol
            .route_owner
            .map_or([90, 220, 255, 230], |o| rgba(owner_color(o)));
        for i in (0..steps).step_by(2) {
            let t = |n: usize| n as f32 / steps as f32 * span;
            out.line(
                ground.route_point(patrol.from, patrol.to, t(i), lift),
                ground.route_point(patrol.from, patrol.to, t(i + 1), lift),
                colour,
            );
        }
        // A route point of a loop gets a small marker: a ring on a post.
        if patrol.route_owner.is_some() {
            let o = Origin {
                ground,
                face: patrol.from.face,
                x: patrol.from.x as f32 / 1000.0,
                y: patrol.from.y as f32 / 1000.0,
                altitude: 0.0,
            };
            out.ring(o, 0.45, colour);
            out.line(o.at(0.0, 0.0, LIFT), o.at(0.0, 0.0, 1.0), colour);
        }
    }
    for route in &hud.trade_routes {
        let steps = (route.length.div_ceil(500) as usize).clamp(2, 4096);
        for i in (0..steps).step_by(2) {
            out.line(
                ground.route_point(route.home, route.target, i as f32 / steps as f32, LIFT),
                ground.route_point(
                    route.home,
                    route.target,
                    (i + 1) as f32 / steps as f32,
                    LIFT,
                ),
                gold,
            );
        }
        let end = if route.to_target {
            route.target
        } else {
            route.home
        };
        let o = Origin {
            ground,
            face: end.face,
            x: end.x as f32 / 1000.0,
            y: end.y as f32 / 1000.0,
            altitude: 0.0,
        };
        // Keep the destination ring outside the city's roof so it remains visible.
        let radius = views
            .iter()
            .find(|v| {
                v.building
                    && v.face == end.face
                    && (v.x - o.x).abs() < 0.001
                    && (v.y - o.y).abs() < 0.001
            })
            .map_or(0.8, |v| {
                f32::from(v.footprint.0.max(v.footprint.1)) * 0.75 + 0.5
            });
        out.ring(o, radius, gold);
        out.line(o.at(0.0, 0.0, LIFT), o.at(0.0, 0.0, 1.4), gold);
    }
    // Capitals (task 131): a band in the owner's colour round the city, outside its economic
    // radius; faded for a capital remembered under the fog.
    for capital in &hud.capitals {
        let origin = Origin {
            ground,
            face: capital.face,
            x: capital.x as f32 / 1000.0,
            y: capital.y as f32 / 1000.0,
            altitude: 0.0,
        };
        let (rgb, alpha) = crate::capitals::emblem_colour(capital.owner, capital.remembered);
        let alpha = if capital.remembered { alpha / 2 } else { 230 };
        out.band(
            origin,
            capital.ring as f32 / 1000.0,
            CAPITAL_BAND,
            [rgb[0], rgb[1], rgb[2], alpha],
        );
    }
    for city in &hud.city_radii {
        let origin = Origin {
            ground,
            face: city.face,
            x: city.x as f32 / 1000.0,
            y: city.y as f32 / 1000.0,
            altitude: 0.0,
        };
        if city.economic > 0 {
            out.dashed_ring(origin, city.economic as f32 / 1000.0, [235, 235, 235, 210]);
        }
        if city.spacing > 0 {
            out.dashed_ring(origin, city.spacing as f32 / 1000.0, RED);
        }
    }
    for view in views
        .iter()
        .filter(|v| v.building && v.under_construction == Some(0.0) && v.construction.is_none())
    {
        let origin = Origin {
            ground,
            face: view.face,
            x: view.x,
            y: view.y,
            altitude: view.altitude,
        };
        out.building_ghost(origin, view, rgba(owner_color(view.owner)), true, 0.0);
    }
    effects::bombardment(out, ground, right, views, hud);
    shields::domes(out, ground, right, views, hud);
    fields::walls(out, ground, hud);
    stellarators::rings(out, ground, views, hud);
    for id in &hud.selected {
        let Ok(index) = views.binary_search_by_key(id, |v| v.id) else {
            continue;
        };
        let view = &views[index];
        // The side's colour, not the team's: an own selection is green whatever its team
        // colour, an inspected enemy red (task 151).
        let colour = crate::Side::of_owner(&hud.sides, view.owner).colour();
        let origin = Origin {
            ground,
            face: view.face,
            x: view.x,
            y: view.y,
            altitude: view.altitude,
        };
        if view.building {
            let (w, h) = (
                f32::from(view.footprint.0.max(1)),
                f32::from(view.footprint.1.max(1)),
            );
            for pad in [0.12, 0.2] {
                out.rect_outline(
                    origin,
                    (-w / 2.0 - pad, -h / 2.0 - pad),
                    (w / 2.0 + pad, h / 2.0 + pad),
                    colour,
                );
            }
        } else {
            let radius = unit_width(view) * 0.75;
            for extra in [0.0, 0.05, 0.1] {
                out.ring(origin, radius + extra, colour);
            }
        }
    }
    // Cities a trader could run a route to, while one is picked: gold rings round them.
    for id in &hud.trade_targets {
        let Ok(index) = views.binary_search_by_key(id, |v| v.id) else {
            continue;
        };
        let view = &views[index];
        let origin = Origin {
            ground,
            face: view.face,
            x: view.x,
            y: view.y,
            altitude: 0.0,
        };
        let (w, h) = (
            f32::from(view.footprint.0.max(1)) / 2.0,
            f32::from(view.footprint.1.max(1)) / 2.0,
        );
        for pad in [0.6, 0.75, 0.9] {
            out.rect_outline(origin, (-w - pad, -h - pad), (w + pad, h + pad), gold);
        }
    }
    for marker in &hud.markers {
        let (x, y) = (marker.x as f32 / 1000.0, marker.y as f32 / 1000.0);
        let origin = Origin {
            ground,
            face: marker.face,
            x,
            y,
            altitude: 0.0,
        };
        let base = origin.at(0.0, 0.0, LIFT);
        let frame = ground.frame(marker.face, x, y);
        let lifted = |h: f32| -> [f32; 3] { std::array::from_fn(|i| base[i] + frame.up[i] * h) };
        match marker.kind {
            MarkerKind::Move | MarkerKind::Attack => {
                let colour = if marker.kind == MarkerKind::Attack {
                    RED
                } else {
                    GREEN
                };
                let progress = (marker.age_ticks as f32 / MARKER_TICKS).clamp(0.0, 1.0);
                let radius = 0.75 - 0.4 * progress;
                out.ring(origin, radius, colour);
                out.ring(origin, radius * 0.45, colour);
                let arm = radius + 0.25;
                out.line(
                    origin.at(-arm, 0.0, LIFT),
                    origin.at(arm, 0.0, LIFT),
                    colour,
                );
                out.line(
                    origin.at(0.0, -arm, LIFT),
                    origin.at(0.0, arm, LIFT),
                    colour,
                );
            }
            MarkerKind::Ground => {
                // A reticle: two rings and four ticks pointing in, gap at the centre.
                out.ring(origin, 0.9, RED);
                out.ring(origin, 0.35, RED);
                for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                    out.line(
                        origin.at(dx * 1.25, dy * 1.25, LIFT),
                        origin.at(dx * 0.55, dy * 0.55, LIFT),
                        RED,
                    );
                }
                if let Some((face, fx, fy)) = marker.from {
                    let unit = Origin {
                        ground,
                        face,
                        x: fx as f32 / 1000.0,
                        y: fy as f32 / 1000.0,
                        altitude: 0.0,
                    };
                    out.line(unit.at(0.0, 0.0, LIFT), origin.at(0.0, 0.0, LIFT), RED);
                }
            }
            MarkerKind::Rally => {
                let step = |dx: f32, h: f32| -> [f32; 3] {
                    std::array::from_fn(|i| base[i] + frame.up[i] * h + frame.ex[i] * dx)
                };
                if let Some((face, fx, fy)) = marker.from {
                    let home = Origin {
                        ground,
                        face,
                        x: fx as f32 / 1000.0,
                        y: fy as f32 / 1000.0,
                        altitude: 0.0,
                    };
                    out.line(home.at(0.0, 0.0, LIFT), base, CYAN);
                }
                out.line(base, lifted(1.6), CYAN);
                out.line(step(0.02, 0.0), step(0.02, 1.6), CYAN);
                out.tri([lifted(1.6), step(0.9, 1.3), lifted(1.0)], CYAN);
            }
        }
    }
    // The line being dragged (task 147b): each site's footprint on the ground and an upright
    // pane along its facing, green where it can stand and red where not; a gate's pane is
    // open in the middle.
    for site in &hud.line {
        let origin = Origin {
            ground,
            face: site.face,
            x: site.x as f32 / 1000.0,
            y: site.y as f32 / 1000.0,
            altitude: 0.0,
        };
        let (line, fill) = if site.valid {
            (GREEN, [60, 220, 80, 95])
        } else {
            (RED, [235, 60, 50, 110])
        };
        let (w, h) = (
            f32::from(site.width.max(1)) / 2.0,
            f32::from(site.height.max(1)) / 2.0,
        );
        let at = |x: f32, y: f32, z: f32| origin.at(x, y, LIFT + z);
        out.quad(
            [
                at(-w, -h, 0.03),
                at(w, -h, 0.03),
                at(w, h, 0.03),
                at(-w, h, 0.03),
            ],
            fill,
        );
        out.rect_outline(origin, (-w, -h), (w, h), line);
        if site.length == 0 {
            continue;
        }
        let (sin, cos) = f32::from(site.facing).to_radians().sin_cos();
        // Every site of a dragged line with a length is a piece of a fortification line.
        let stretch = crate::scene::diagonal_stretch(f32::from(site.facing), true);
        let half = f32::from(site.length) / 2.0 * stretch;
        let mut pane = rgba(owner_color(site.owner));
        pane[3] = 70;
        let spans: &[(f32, f32)] = if site.gate {
            &[(-1.0, -0.6), (0.6, 1.0)]
        } else {
            &[(-1.0, 1.0)]
        };
        for &(a, b) in spans {
            let (a, b) = (a * half, b * half);
            let (p, q) = ((a * cos, a * sin), (b * cos, b * sin));
            out.quad(
                [
                    at(p.0, p.1, 0.0),
                    at(q.0, q.1, 0.0),
                    at(q.0, q.1, 1.1),
                    at(p.0, p.1, 1.1),
                ],
                pane,
            );
            out.line(at(p.0, p.1, 1.1), at(q.0, q.1, 1.1), line);
        }
        if site.gate {
            let (p, q) = ((-half * cos, -half * sin), (half * cos, half * sin));
            out.line(at(p.0, p.1, 1.4), at(q.0, q.1, 1.4), line);
        }
    }
    if let Some(p) = &hud.placement {
        let (cx, cy) = (p.x as f32 / 1000.0, p.y as f32 / 1000.0);
        let origin = Origin {
            ground,
            face: p.face,
            x: cx,
            y: cy,
            altitude: 0.0,
        };
        let (w, h) = (f32::from(p.width.max(1)), f32::from(p.height.max(1)));
        let (min, max) = ((-w / 2.0, -h / 2.0), (w / 2.0, h / 2.0));
        let (line, fill) = match p.valid {
            Some(true) => (GREEN, [60, 220, 80, 105]),
            Some(false) => (RED, [235, 60, 50, 115]),
            None => (AMBER, [240, 176, 48, 90]),
        };
        let at = |x: f32, y: f32| origin.at(x, y, LIFT + 0.03);
        for j in 0..p.height.max(1) {
            for i in 0..p.width.max(1) {
                let (x0, y0) = (min.0 + f32::from(i), min.1 + f32::from(j));
                out.quad(
                    [
                        at(x0, y0),
                        at(x0 + 1.0, y0),
                        at(x0 + 1.0, y0 + 1.0),
                        at(x0, y0 + 1.0),
                    ],
                    fill,
                );
            }
        }
        let view = EntityView {
            id: 0,
            kind: p.kind,
            owner: p.owner,
            face: p.face,
            x: cx,
            y: cy,
            facing_deg: 0.0,
            hp_frac: 1.0,
            building: true,
            line_piece: p.line_piece,
            footprint: p.size,
            radius: 0.0,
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
            altitude: 0.0,
            shot: None,
            aim: None,
            spacecraft: false,
            flight: 0.0,
            aircraft: false,
            hover: crate::Hover::Circle,
            cloud: None,
            activity: Default::default(),
        };
        out.building_ghost(origin, &view, line, false, f32::from(p.facing));
        out.rect_outline(origin, min, max, line);
        out.rect_outline(
            origin,
            (min.0 + 0.05, min.1 + 0.05),
            (max.0 - 0.05, max.1 - 0.05),
            line,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hud::{HudMarker, HudPlacement};

    fn unit(id: u32) -> EntityView {
        EntityView {
            id,
            kind: 1,
            owner: 1,
            face: 0,
            x: 10.0,
            y: 12.0,
            facing_deg: 0.0,
            hp_frac: 0.6,
            building: false,
            line_piece: false,
            footprint: (1, 1),
            radius: 0.3,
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
            altitude: 0.0,
            shot: None,
            aim: None,
            spacecraft: false,
            flight: 0.0,
            aircraft: false,
            hover: crate::Hover::Circle,
            cloud: None,
            activity: Default::default(),
        }
    }

    #[test]
    fn route_line_conforms_to_the_globe() {
        let globe = crate::Globe::new(&crate::PlanetScene {
            sea_level: None,
            n: 64,
            kinds: vec![crate::TileKind::Land; 6 * 64 * 64],
            heights: vec![0; 6 * 64 * 64],
            feature_colors: Default::default(),
            starts: vec![],
            nodes: vec![],
            sun: Default::default(),
        });
        let home = crate::SurfacePos {
            face: 0,
            x: 62_000,
            y: 32_000,
        };
        let target = globe.step_on(home, 25_000, 0);
        assert_ne!(home.face, target.face, "route crosses a face seam");
        let mut hud = HudSnapshot {
            trade_routes: vec![crate::HudTradeRoute {
                home,
                target,
                to_target: true,
                length: 25_000,
            }],
            ..HudSnapshot::default()
        };
        let mut out = OverlayGeometry::default();
        build_overlays_on(&[], &globe, [1.0, 0.0, 0.0], &hud, &mut out);
        assert!(out.lines.len() > 50);
        for line in out.lines.iter().take(25) {
            for p in [line.a, line.b] {
                let radius = p.iter().map(|x| x * x).sum::<f32>().sqrt();
                assert!((radius - globe.radius() - LIFT).abs() < 0.002);
            }
        }
        // Flat routes follow slopes too, and changing direction moves the endpoint marker.
        hud.trade_routes[0].home = crate::SurfacePos {
            face: 0,
            x: 1000,
            y: 1000,
        };
        hud.trade_routes[0].target = crate::SurfacePos {
            face: 0,
            x: 26_000,
            y: 1000,
        };
        let slope = |x: f32, y: f32| x * 0.1 + y * 0.05;
        let city = EntityView {
            building: true,
            line_piece: false,
            footprint: (7, 7),
            x: 26.0,
            y: 1.0,
            ..unit(9)
        };
        build_overlays(&[city], &slope, &hud, 0.0, &mut out);
        assert!(
            (out.lines[25].a[0] - 26.0).abs() > 5.0,
            "destination ring clears the city roof"
        );
        for line in out.lines.iter().take(25) {
            for p in [line.a, line.b] {
                assert!((p[1] - slope(p[0], p[2]) - LIFT).abs() < 0.001);
            }
        }
        let pole = out.lines.last().unwrap();
        assert_eq!(pole.a[0], 26.0);
        hud.trade_routes[0].to_target = false;
        build_overlays(&[], &slope, &hud, 0.0, &mut out);
        assert_eq!(out.lines.last().unwrap().a[0], 1.0);
    }

    #[test]
    fn contour_and_ghost_follow_the_footprint() {
        let mut hud = HudSnapshot {
            placement: Some(HudPlacement {
                face: 0,
                x: 20_000,
                y: 30_000,
                width: 4,
                height: 2,
                kind: 3,
                owner: 1,
                valid: Some(true),
                facing: 0,
                size: (4, 2),
                line_piece: false,
            }),
            ..HudSnapshot::default()
        };
        let slope = |x: f32, y: f32| x * 0.02 + y * 0.01;
        let mut out = OverlayGeometry::default();
        build_overlays(&[], &slope, &hud, 0.0, &mut out);
        let ghost: Vec<_> = out.tris.iter().filter(|t| t.colour[3] == 48).collect();
        assert!(!ghost.is_empty());
        let vertices: Vec<_> = ghost.iter().flat_map(|t| t.v).collect();
        assert!(
            vertices
                .iter()
                .all(|p| (18.0..=22.0).contains(&p[0]) && (29.0..=31.0).contains(&p[2]))
        );
        let top = 1.0 + 3.0 * 0.4 + 0.15 * 4.0;
        for p in &vertices {
            let lift = p[1] - slope(p[0], p[2]);
            assert!((lift - LIFT).abs() < 1e-4 || (lift - top).abs() < 1e-4);
        }
        assert!(out.tris.iter().any(|t| t.colour == GREEN));
        // At zero construction work, sites get the same full-height ghost and dashed contour.
        let site = EntityView {
            building: true,
            line_piece: false,
            footprint: (4, 2),
            kind: 3,
            x: 20.0,
            y: 30.0,
            carrying: false,
            kept: 0,
            capacity: 0,
            aboard: 0,
            swimming: false,
            lift: 0.0,
            pod: 0.0,
            engines: false,
            carry_node: false,
            under_construction: Some(0.0),
            construction: None,
            model: None,
            activity: Default::default(),
            ..unit(7)
        };
        hud.placement = None;
        build_overlays(std::slice::from_ref(&site), &slope, &hud, 0.0, &mut out);
        assert!(out.tris.iter().any(|t| t.colour[3] == 48));
        let site = EntityView {
            under_construction: Some(0.1),
            construction: None,
            model: None,
            activity: Default::default(),
            ..site
        };
        build_overlays(&[site], &slope, &hud, 0.0, &mut out);
        assert!(out.tris.is_empty());
    }

    #[test]
    fn city_radius_circle_has_the_right_radius() {
        let hud = HudSnapshot {
            city_radii: vec![crate::HudCityRadius {
                face: 0,
                x: 20_000,
                y: 30_000,
                economic: 16_000,
                spacing: 20_000,
                minimap: true,
            }],
            ..HudSnapshot::default()
        };
        let mut out = OverlayGeometry::default();
        build_overlays(&[], &|_, _| 0.0, &hud, 0.0, &mut out);
        assert!(out.lines.len() > 100);
        for line in &out.lines {
            let radius = if line.colour == RED { 20.0 } else { 16.0 };
            for p in [line.a, line.b] {
                assert!(((p[0] - 20.0).hypot(p[2] - 30.0) - radius).abs() < 1e-4);
                assert_eq!(p[1], LIFT);
            }
        }
    }

    /// Task 131: a band in the owner's colour round each capital, outside the city's radius;
    /// fainter for a capital remembered under the fog.
    #[test]
    fn a_capital_wears_a_band_in_its_owners_colour() {
        let capital = |owner: u8, remembered: bool| crate::HudCapital {
            city: 5,
            owner,
            face: 0,
            x: 20_000,
            y: 30_000,
            ring: 17_500,
            remembered,
        };
        let mut out = OverlayGeometry::default();
        build_overlays(&[], &|_, _| 0.0, &HudSnapshot::default(), 0.0, &mut out);
        assert!(out.lines.is_empty() && out.tris.is_empty());
        for remembered in [false, true] {
            let hud = HudSnapshot {
                capitals: vec![capital(2, remembered)],
                ..HudSnapshot::default()
            };
            build_overlays(&[], &|_, _| 0.0, &hud, 0.0, &mut out);
            assert!(!out.tris.is_empty() && !out.lines.is_empty());
            let (rgb, _) = crate::capitals::emblem_colour(2, remembered);
            for line in &out.lines {
                assert_eq!(line.colour[..3], rgb);
                assert_eq!(line.colour[3] < 200, remembered, "{:?}", line.colour);
                for p in [line.a, line.b] {
                    let r = (p[0] - 20.0).hypot(p[2] - 30.0);
                    assert!((r - 17.5).abs() <= CAPITAL_BAND / 2.0 + 1e-3, "{r}");
                }
            }
        }
    }

    #[test]
    fn ghost_and_city_circles_conform_to_the_globe() {
        let n = 64;
        let globe = crate::Globe::new(&crate::PlanetScene {
            sea_level: None,
            n,
            kinds: vec![crate::TileKind::Land; 6 * (n * n) as usize],
            heights: vec![0; 6 * (n * n) as usize],
            feature_colors: Default::default(),
            starts: vec![],
            nodes: vec![],
            sun: Default::default(),
        });
        let hud = HudSnapshot {
            placement: Some(HudPlacement {
                face: 2,
                x: 32_000,
                y: 32_000,
                width: 7,
                height: 7,
                kind: 1,
                owner: 1,
                valid: Some(true),
                facing: 0,
                size: (7, 7),
                line_piece: false,
            }),
            city_radii: vec![crate::HudCityRadius {
                face: 2,
                x: 32_000,
                y: 32_000,
                economic: 16_000,
                spacing: 0,
                minimap: false,
            }],
            ..HudSnapshot::default()
        };
        let mut out = OverlayGeometry::default();
        build_overlays_on(&[], &globe, [1.0, 0.0, 0.0], &hud, &mut out);
        let radius = crate::globe::planet_radius(n);
        for line in &out.lines {
            for p in [line.a, line.b] {
                let length = p.iter().map(|v| v * v).sum::<f32>().sqrt();
                assert!(length >= radius - 0.001 && length < radius + 4.0);
            }
        }
        assert!(out.tris.iter().any(|t| t.colour[3] == 48));
    }

    #[test]
    fn selected_unit_gets_a_ring_and_no_3d_health_bar() {
        let hud = HudSnapshot {
            selected: vec![1],
            ..HudSnapshot::default()
        };
        let mut out = OverlayGeometry::default();
        build_overlays(&[unit(1), unit(2)], &|_, _| 0.0, &hud, 0.0, &mut out);
        assert_eq!(out.lines.len(), RING_SEGMENTS * 3);
        // The health bar is drawn on the 2D batch, not here.
        assert!(out.tris.is_empty());
        // Green for an own selection whatever the team colour (task 151), red for an enemy's.
        assert!(
            out.lines
                .iter()
                .all(|l| l.colour == crate::Side::Own.colour())
        );
        let inspected = HudSnapshot {
            sides: vec![crate::Side::Neutral, crate::Side::Enemy],
            ..hud.clone()
        };
        build_overlays(&[unit(1)], &|_, _| 0.0, &inspected, 0.0, &mut out);
        assert!(
            out.lines
                .iter()
                .all(|l| l.colour == crate::Side::Enemy.colour())
        );
        // An unselected unit draws nothing.
        build_overlays(&[unit(2)], &|_, _| 0.0, &hud, 0.0, &mut out);
        assert!(out.lines.is_empty() && out.tris.is_empty());
    }

    #[test]
    fn orbital_selection_follows_the_ships_altitude() {
        let mut ship = unit(1);
        ship.altitude = 8.0;
        let hud = HudSnapshot {
            selected: vec![1],
            ..HudSnapshot::default()
        };
        let mut out = OverlayGeometry::default();
        build_overlays(&[ship], &|_, _| 2.0, &hud, 0.0, &mut out);
        let selection = crate::Side::Own.colour();
        let rings: Vec<_> = out.lines.iter().filter(|l| l.colour == selection).collect();
        assert_eq!(rings.len(), RING_SEGMENTS * 3);
        assert!(rings.iter().all(|l| (l.a[1] - (8.0 + LIFT)).abs() < 0.001));
    }

    #[test]
    fn placement_footprint_is_green_or_red() {
        let mut hud = HudSnapshot {
            placement: Some(HudPlacement {
                face: 0,
                width: 3,
                height: 2,
                x: 20_500,
                y: 30_000,
                kind: 1,
                owner: 1,
                valid: Some(true),
                facing: 0,
                size: (3, 2),
                line_piece: false,
            }),
            ..HudSnapshot::default()
        };
        let mut out = OverlayGeometry::default();
        build_overlays(&[], &|_, _| 0.0, &hud, 0.0, &mut out);
        // 6 tiles, 2 triangles each.
        assert!(out.tris.len() > 12);
        let green = out.tris[0].colour;
        assert!(green[1] > green[0]);
        hud.placement.as_mut().unwrap().valid = Some(false);
        build_overlays(&[], &|_, _| 0.0, &hud, 0.0, &mut out);
        let red = out.tris[0].colour;
        assert!(red[0] > red[1]);
    }

    /// Task 177: a barracks turned 45 degrees keeps its true size, a wall segment turned so is
    /// stretched to span its tiles corner to corner, and the ghost reaches as far along its
    /// facing as the model it stands for is drawn.
    #[test]
    fn a_turned_ghost_is_stretched_only_for_a_line_piece_as_its_model_is() {
        let reach = |size: (u8, u8), line_piece: bool| {
            let hud = HudSnapshot {
                placement: Some(HudPlacement {
                    face: 0,
                    width: size.0.max(size.1),
                    height: size.0.max(size.1),
                    x: 20_000,
                    y: 30_000,
                    kind: 3,
                    owner: 1,
                    valid: Some(true),
                    facing: 45,
                    size,
                    line_piece,
                }),
                ..HudSnapshot::default()
            };
            let mut out = OverlayGeometry::default();
            build_overlays(&[], &|_, _| 0.0, &hud, 0.0, &mut out);
            let (along, across) = (
                [std::f32::consts::FRAC_1_SQRT_2; 2],
                [
                    -std::f32::consts::FRAC_1_SQRT_2,
                    std::f32::consts::FRAC_1_SQRT_2,
                ],
            );
            let ghost = out.tris.iter().filter(|t| t.colour[3] == 48);
            let points: Vec<(f32, f32)> = ghost
                .flat_map(|t| t.v)
                .map(|p| (p[0] - 20.0, p[2] - 30.0))
                .collect();
            let most = |axis: [f32; 2]| {
                points
                    .iter()
                    .map(|p| (p.0 * axis[0] + p.1 * axis[1]).abs())
                    .fold(0.0_f32, f32::max)
            };
            (most(along), most(across))
        };
        // The model of each, drawn on flat ground facing 45 degrees.
        let frame = crate::entities::GroundFrame {
            origin: [0.0; 3],
            ex: [1.0, 0.0, 0.0],
            up: [0.0, 1.0, 0.0],
            ey: [0.0, 0.0, 1.0],
        };
        let drawn = |line_piece: bool| {
            let view = EntityView {
                building: true,
                line_piece,
                facing_deg: 45.0,
                ..unit(1)
            };
            let (x, z) = crate::scene::model_axes(&view, &frame);
            let length = |v: [f32; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            (length(x), length(z))
        };
        // A 4 by 4 barracks: unstretched, 2 tiles from its centre each way, as its model.
        let (along, across) = reach((4, 4), false);
        assert!(
            (along - 2.0).abs() < 1e-3 && (across - 2.0).abs() < 1e-3,
            "{along} {across}"
        );
        let (x, z) = drawn(false);
        assert!((x - 1.0).abs() < 1e-5 && (z - 1.0).abs() < 1e-5, "{x} {z}");
        assert!((along - 2.0 * x).abs() < 1e-3);
        // A 1 by 1 wall segment: √2 along its line, as its model, so it meets its neighbours.
        let (along, across) = reach((1, 1), true);
        let root2 = std::f32::consts::SQRT_2;
        assert!((along - root2 / 2.0).abs() < 1e-3, "{along}");
        assert!((across - 0.5).abs() < 1e-3, "{across}");
        let (x, z) = drawn(true);
        assert!(
            (x - root2).abs() < 1e-5 && (z - 1.0).abs() < 1e-5,
            "{x} {z}"
        );
        assert!((along - 0.5 * x).abs() < 1e-3);
        // Square on: neither is stretched.
        assert_eq!(crate::scene::diagonal_stretch(90.0, true), 1.0);
        assert_eq!(crate::scene::diagonal_stretch(135.0, false), 1.0);
        assert_eq!(crate::scene::diagonal_stretch(315.0, true), root2);
    }

    #[test]
    fn move_and_attack_markers_shrink() {
        let marker = |kind, age_ticks| HudMarker {
            face: 0,
            x: 5000,
            y: 5000,
            kind,
            age_ticks,
            from: None,
        };
        let radius_of = |age| {
            let hud = HudSnapshot {
                markers: vec![marker(MarkerKind::Move, age)],
                ..HudSnapshot::default()
            };
            let mut out = OverlayGeometry::default();
            build_overlays(&[], &|_, _| 0.0, &hud, 0.0, &mut out);
            out.lines[0].a[0] - 5.0
        };
        assert!(radius_of(8) < radius_of(0));
    }
}
