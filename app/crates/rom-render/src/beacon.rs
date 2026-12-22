// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The beacon over the person's own avatar (task 253): a column of light rising from a ring on
//! the ground, in the player's colour, drawn on the picture after the world so no hill and no
//! forest hides it. It keeps one size on screen from the ground to the system view, where the
//! planet is a small sphere; on the far side of the planet it shows faint. When the avatar is
//! off the picture an arrow at the edge of the world area points to it. Other avatars have no
//! beacon.

use raylib::prelude::{Color, RaylibDraw, Vector2};

use crate::bars::behind_sphere;
use crate::entities::GroundFrame;
use crate::hud_layout::Rect;
use crate::pick::View;

/// The person's own avatar as the HUD snapshot carries it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HudBeacon {
    /// The planet it stands on: a universe body id.
    pub body: u32,
    /// Where on that planet: face and milli-tiles.
    pub face: u8,
    /// Milli-tiles across the face.
    pub x: i32,
    /// Milli-tiles down the face.
    pub y: i32,
    /// Its owner, for the colour.
    pub owner: u8,
}

/// Height of the column on screen, in pixels at HUD scale 1.
const COLUMN: f32 = 150.0;
/// Width of the column's glow and of its bright core, in pixels at HUD scale 1.
const GLOW_WIDTH: f32 = 16.0;
const CORE_WIDTH: f32 = 3.0;
/// Pieces the column is drawn in, fading toward its top.
const COLUMN_PIECES: usize = 12;
/// Smallest radius of the ring on screen, in pixels at HUD scale 1, and on the ground, in tiles.
const RING_PIXELS: f32 = 14.0;
const RING_TILES: f32 = 1.2;
/// Largest radius of the ring, as a share of the planet's radius.
const RING_SHARE: f32 = 0.05;
/// Corners of the ring.
const RING_SEGMENTS: usize = 32;
/// How much farther than the ring a ripple spreads before it is gone.
const RIPPLE_SPREAD: f32 = 1.6;
/// Opacity of a beacon on the far side of the planet.
const FAR_SIDE: f32 = 0.35;
/// Distance of the edge arrow's tip from the world area's edge, and its length, in pixels at HUD
/// scale 1.
const ARROW_MARGIN: f32 = 18.0;
const ARROW_LENGTH: f32 = 26.0;

/// The beacon placed on the picture, in pixels.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ScreenBeacon {
    /// The foot of the column, on the ground under the avatar.
    pub(crate) base: (f32, f32),
    /// The top of the column.
    pub(crate) top: (f32, f32),
    /// The ring on the ground, and a ripple spreading from it.
    pub(crate) ring: Vec<(f32, f32)>,
    pub(crate) ripple: Vec<(f32, f32)>,
    /// How far the ripple has spread, 0 to 1.
    pub(crate) pulse: f32,
    pub(crate) rgb: [u8; 3],
    /// 1, or faint on the far side of the planet.
    pub(crate) opacity: f32,
}

/// An arrow at the edge of the world area pointing to the avatar off the picture: the tip and
/// the unit direction it points along, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EdgeArrow {
    /// The tip.
    pub tip: (f32, f32),
    /// The direction from the picture's middle toward the avatar.
    pub dir: (f32, f32),
}

/// Where the avatar shows on the picture.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Marked {
    /// On the picture: the beacon.
    Beacon(ScreenBeacon),
    /// Off it: an arrow at the edge, in the player's colour.
    Arrow(EdgeArrow, [u8; 3]),
}

/// Where a ray from the middle of `area` along `dir` leaves it, `margin` pixels inside its
/// edges. A direction of no length points down.
pub fn edge_point(area: Rect, margin: f32, dir: (f32, f32)) -> (f32, f32) {
    let (cx, cy) = (area.x + area.w / 2.0, area.y + area.h / 2.0);
    let half_w = (area.w / 2.0 - margin).max(1.0);
    let half_h = (area.h / 2.0 - margin).max(1.0);
    let length = dir.0.hypot(dir.1);
    let (dx, dy) = if length > 1e-6 {
        (dir.0 / length, dir.1 / length)
    } else {
        (0.0, 1.0)
    };
    // The ray reaches the nearer of the vertical and the horizontal edges first.
    let tx = if dx.abs() > 1e-6 {
        half_w / dx.abs()
    } else {
        f32::INFINITY
    };
    let ty = if dy.abs() > 1e-6 {
        half_h / dy.abs()
    } else {
        f32::INFINITY
    };
    let t = tx.min(ty);
    (cx + dx * t, cy + dy * t)
}

/// The edge arrow toward a point the camera sees at `screen` (`None` behind the camera, where
/// `across` gives its direction on the picture instead): `None` while the point is inside the
/// world area `area`, `margin` pixels in from its edges.
pub fn edge_arrow(
    area: Rect,
    margin: f32,
    screen: Option<(f32, f32)>,
    across: (f32, f32),
) -> Option<EdgeArrow> {
    let (cx, cy) = (area.x + area.w / 2.0, area.y + area.h / 2.0);
    let dir = match screen {
        Some((x, y)) => {
            let inside = x >= area.x + margin
                && x <= area.x + area.w - margin
                && y >= area.y + margin
                && y <= area.y + area.h - margin;
            if inside {
                return None;
            }
            (x - cx, y - cy)
        }
        None => across,
    };
    let length = dir.0.hypot(dir.1);
    let dir = if length > 1e-6 {
        (dir.0 / length, dir.1 / length)
    } else {
        (0.0, 1.0)
    };
    Some(EdgeArrow {
        tip: edge_point(area, margin, dir),
        dir,
    })
}

/// Marks the avatar standing at `ground` (its frame on a planet of `radius` tiles, centred at the
/// origin of the frame `view` looks into) on a picture whose world area is `area`, at HUD scale
/// `scale`; `pulse` (0 to 1) is how far the ripple has spread.
pub(crate) fn mark(
    view: &View,
    ground: &GroundFrame,
    radius: f32,
    area: Rect,
    (scale, pulse): (f32, f32),
    rgb: [u8; 3],
) -> Marked {
    let base = ground.origin;
    let margin = ARROW_MARGIN * scale;
    let screen = view.project(base).map(|(x, y, _)| (x, y));
    if let Some(arrow) = edge_arrow(area, margin, screen, view.across(base)) {
        return Marked::Arrow(arrow, rgb);
    }
    let foot = screen.unwrap_or((0.0, 0.0));
    let per_pixel = view.per_pixel(base);
    let column = COLUMN * scale;
    // The column stands along the ground's up as the picture shows it; seen from straight above
    // it stands up the screen.
    let up = view
        .project(ground.at([0.0, column * per_pixel, 0.0]))
        .map(|(x, y, _)| (x - foot.0, y - foot.1))
        .filter(|(dx, dy)| dx.hypot(*dy) > 0.25 * column)
        .map_or((0.0, -1.0), |(dx, dy)| {
            let l = dx.hypot(dy);
            (dx / l, dy / l)
        });
    let top = (foot.0 + up.0 * column, foot.1 + up.1 * column);
    // Never wider than a part of the planet: seen from far the ring shrinks with it.
    let ring_tiles = (RING_PIXELS * scale * per_pixel)
        .max(RING_TILES)
        .min(RING_SHARE * radius);
    let circle = |tiles: f32| -> Vec<(f32, f32)> {
        (0..=RING_SEGMENTS)
            .filter_map(|i| {
                let a = i as f32 / RING_SEGMENTS as f32 * std::f32::consts::TAU;
                view.project(ground.at([a.cos() * tiles, 0.05, a.sin() * tiles]))
                    .map(|(x, y, _)| (x, y))
            })
            .collect()
    };
    let ring = circle(ring_tiles);
    let pulse = pulse.clamp(0.0, 1.0);
    let ripple = circle(ring_tiles * (1.0 + RIPPLE_SPREAD * pulse));
    let ground_radius = base.iter().map(|c| c * c).sum::<f32>().sqrt();
    let far = behind_sphere(
        view.eye(),
        base,
        [0.0; 3],
        ground_radius.min(radius) * 0.999,
    );
    Marked::Beacon(ScreenBeacon {
        base: foot,
        top,
        ring,
        ripple,
        pulse,
        rgb,
        opacity: if far { FAR_SIDE } else { 1.0 },
    })
}

/// Smallest radius of the grace shield on screen, in pixels at HUD scale 1, and on the ground,
/// in tiles.
const SHIELD_PIXELS: f32 = 20.0;
const SHIELD_TILES: f32 = 1.0;
/// Highlights sweeping round the shield, and the turns a second each makes.
const SHIELD_GLINTS: usize = 3;
const SHIELD_TURNS: f32 = 0.35;

/// The shield shimmering over an avatar in its arrival grace (task 253), in pixels.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Shimmer {
    /// The middle of the bubble, a little above the ground.
    pub(crate) centre: (f32, f32),
    /// Its radius on screen.
    pub(crate) radius: f32,
    pub(crate) rgb: [u8; 3],
    /// The time it shimmers at, in seconds.
    pub(crate) seconds: f32,
}

/// The shield over an avatar in its grace standing at `ground` (a planet of `radius` tiles), at
/// HUD scale `scale` and `seconds` into the shimmer's cycle; none off the picture or on the far
/// side of the planet. Any avatar in its grace has one, so attackers know.
pub(crate) fn shimmer(
    view: &View,
    ground: &GroundFrame,
    radius: f32,
    area: Rect,
    (scale, seconds): (f32, f32),
    rgb: [u8; 3],
) -> Option<Shimmer> {
    let base = ground.origin;
    let per_pixel = view.per_pixel(base);
    let tiles = (SHIELD_PIXELS * scale * per_pixel)
        .max(SHIELD_TILES)
        .min(RING_SHARE * radius);
    let ground_radius = base.iter().map(|c| c * c).sum::<f32>().sqrt();
    if behind_sphere(
        view.eye(),
        base,
        [0.0; 3],
        ground_radius.min(radius) * 0.999,
    ) {
        return None;
    }
    let (x, y, _) = view.project(ground.at([0.0, 0.5 * tiles, 0.0]))?;
    let pixels = tiles / per_pixel.max(f32::EPSILON);
    let inside = x + pixels >= area.x
        && x - pixels <= area.x + area.w
        && y + pixels >= area.y
        && y - pixels <= area.y + area.h;
    inside.then_some(Shimmer {
        centre: (x, y),
        radius: pixels,
        rgb,
        seconds,
    })
}

/// Draws a grace shield: a faint bubble, its rim breathing, and glints sweeping round it.
pub(crate) fn draw_shimmer(d: &mut impl RaylibDraw, s: &Shimmer, scale: f32) {
    let tone = lighter(s.rgb, 0.65);
    let breath = 0.5 + 0.5 * (s.seconds * std::f32::consts::TAU * 0.8).sin();
    let centre = Vector2::new(s.centre.0, s.centre.1);
    d.draw_circle_v(centre, s.radius, colour(tone, 0.08 + 0.06 * breath));
    let rim = 1.5 * scale;
    d.draw_ring(
        centre,
        s.radius - rim,
        s.radius + rim,
        0.0,
        360.0,
        48,
        colour(tone, 0.35 + 0.3 * breath),
    );
    for i in 0..SHIELD_GLINTS {
        let start = (s.seconds * SHIELD_TURNS + i as f32 / SHIELD_GLINTS as f32) * 360.0;
        d.draw_ring(
            centre,
            s.radius - 2.0 * rim,
            s.radius + 2.0 * rim,
            start,
            start + 40.0,
            12,
            colour([235, 250, 255], 0.55),
        );
    }
}

fn colour(rgb: [u8; 3], alpha: f32) -> Color {
    Color::new(
        rgb[0],
        rgb[1],
        rgb[2],
        (alpha.clamp(0.0, 1.0) * 255.0) as u8,
    )
}

fn lighter(rgb: [u8; 3], by: f32) -> [u8; 3] {
    rgb.map(|c| (f32::from(c) + (255.0 - f32::from(c)) * by) as u8)
}

fn polyline(d: &mut impl RaylibDraw, points: &[(f32, f32)], width: f32, tint: Color) {
    for pair in points.windows(2) {
        d.draw_line_ex(
            Vector2::new(pair[0].0, pair[0].1),
            Vector2::new(pair[1].0, pair[1].1),
            width,
            tint,
        );
    }
}

/// Draws what [`mark`] placed, over the world and under the HUD.
pub(crate) fn draw(d: &mut impl RaylibDraw, marked: &Marked, scale: f32) {
    match marked {
        Marked::Beacon(b) => draw_beacon(d, b, scale),
        Marked::Arrow(arrow, rgb) => draw_arrow(d, arrow, *rgb, scale),
    }
}

fn draw_beacon(d: &mut impl RaylibDraw, b: &ScreenBeacon, scale: f32) {
    let o = b.opacity;
    let bright = lighter(b.rgb, 0.45);
    // The ripple first, then the ring, dark under bright so it reads on any ground.
    polyline(
        d,
        &b.ripple,
        2.0 * scale,
        colour(b.rgb, 0.8 * o * (1.0 - b.pulse)),
    );
    polyline(
        d,
        &b.ring,
        5.0 * scale,
        Color::new(0, 0, 0, (110.0 * o) as u8),
    );
    polyline(d, &b.ring, 2.5 * scale, colour(bright, o));
    // The column: a wide soft glow and a bright core, both fading toward the top.
    let along = |t: f32| {
        Vector2::new(
            b.base.0 + (b.top.0 - b.base.0) * t,
            b.base.1 + (b.top.1 - b.base.1) * t,
        )
    };
    for i in 0..COLUMN_PIECES {
        let (t0, t1) = (
            i as f32 / COLUMN_PIECES as f32,
            (i + 1) as f32 / COLUMN_PIECES as f32,
        );
        let fade = (1.0 - t0).powf(1.3);
        d.draw_line_ex(
            along(t0),
            along(t1),
            GLOW_WIDTH * scale,
            colour(b.rgb, 0.28 * fade * o),
        );
        d.draw_line_ex(
            along(t0),
            along(t1),
            CORE_WIDTH * scale,
            colour(bright, 0.95 * fade * o),
        );
    }
    d.draw_circle_v(along(0.0), 3.5 * scale, colour(bright, o));
}

fn draw_arrow(d: &mut impl RaylibDraw, arrow: &EdgeArrow, rgb: [u8; 3], scale: f32) {
    let (dx, dy) = arrow.dir;
    let (nx, ny) = (-dy, dx);
    let length = ARROW_LENGTH * scale;
    let half = 0.55 * length;
    let tip = Vector2::new(arrow.tip.0, arrow.tip.1);
    let back = (arrow.tip.0 - dx * length, arrow.tip.1 - dy * length);
    let left = Vector2::new(back.0 + nx * half, back.1 + ny * half);
    let right = Vector2::new(back.0 - nx * half, back.1 - ny * half);
    let bright = lighter(rgb, 0.35);
    // Both windings: raylib fills only one of them.
    for (a, b, c) in [(tip, left, right), (tip, right, left)] {
        d.draw_triangle(a, b, c, colour(bright, 1.0));
    }
    for (a, b) in [(tip, left), (left, right), (right, tip)] {
        d.draw_line_ex(a, b, 2.0 * scale, Color::new(8, 10, 18, 230));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area() -> Rect {
        Rect::new(0.0, 100.0, 800.0, 400.0)
    }

    #[test]
    fn a_point_on_the_picture_has_no_arrow() {
        assert_eq!(
            edge_arrow(area(), 10.0, Some((400.0, 300.0)), (0.0, 0.0)),
            None
        );
        assert_eq!(
            edge_arrow(area(), 10.0, Some((15.0, 115.0)), (0.0, 0.0)),
            None
        );
    }

    #[test]
    fn the_arrow_stands_on_the_edge_toward_the_point() {
        // Far to the right, level with the middle: on the right edge, pointing right.
        let a = edge_arrow(area(), 10.0, Some((5000.0, 300.0)), (0.0, 0.0)).unwrap();
        assert!((a.tip.0 - 790.0).abs() < 1e-3 && (a.tip.1 - 300.0).abs() < 1e-3);
        assert!((a.dir.0 - 1.0).abs() < 1e-6);
        // Above the picture: on the top edge.
        let a = edge_arrow(area(), 10.0, Some((420.0, -900.0)), (0.0, 0.0)).unwrap();
        assert!((a.tip.1 - 110.0).abs() < 1e-3);
        assert!(a.tip.0 > 400.0 && a.tip.0 < 410.0);
        // Down and to the left at a slant: on the bottom edge or the left one, inside the area.
        let a = edge_arrow(area(), 10.0, Some((-300.0, 900.0)), (0.0, 0.0)).unwrap();
        let on_left = (a.tip.0 - 10.0).abs() < 1e-3;
        let on_bottom = (a.tip.1 - 490.0).abs() < 1e-3;
        assert!(on_left || on_bottom, "{:?}", a.tip);
        assert!(a.tip.0 >= 10.0 - 1e-3 && a.tip.1 <= 490.0 + 1e-3);
        // The tip lies on the ray from the middle toward the point.
        let (cx, cy) = (400.0, 300.0);
        let cross = (a.tip.0 - cx) * (900.0 - cy) - (a.tip.1 - cy) * (-300.0 - cx);
        assert!(cross.abs() < 1e-2 * 800.0 * 600.0);
    }

    #[test]
    fn behind_the_camera_the_arrow_follows_the_direction_given() {
        let a = edge_arrow(area(), 10.0, None, (-1.0, 0.0)).unwrap();
        assert!((a.tip.0 - 10.0).abs() < 1e-3 && (a.tip.1 - 300.0).abs() < 1e-3);
        assert_eq!(a.dir, (-1.0, 0.0));
    }

    #[test]
    fn the_beacon_stands_up_from_the_avatar_and_the_arrow_takes_over_off_screen() {
        // A camera above a flat ground (a planet so large it is flat here) looking down at a
        // slant at the avatar.
        let radius = 10_000.0;
        let ground = GroundFrame {
            origin: [0.0, radius, 0.0],
            ex: [1.0, 0.0, 0.0],
            up: [0.0, 1.0, 0.0],
            ey: [0.0, 0.0, 1.0],
        };
        let view = View::looking(
            [0.0, radius + 30.0, 40.0],
            [0.0, radius, 0.0],
            [0.0, 1.0, 0.0],
            (800.0, 600.0),
            0.0,
        );
        let area = Rect::new(0.0, 0.0, 800.0, 600.0);
        let Marked::Beacon(b) = mark(&view, &ground, radius, area, (1.0, 0.5), [200, 40, 40])
        else {
            panic!("on screen");
        };
        assert!((b.base.0 - 400.0).abs() < 1.0 && (b.base.1 - 300.0).abs() < 1.0);
        // Up the screen, a column's height.
        assert!(b.top.1 < b.base.1 - COLUMN * 0.99);
        assert!(b.ring.len() > RING_SEGMENTS / 2 && b.ripple.len() == b.ring.len());
        assert_eq!(b.opacity, 1.0);
        // Turned away, the avatar is behind the camera: an arrow at the edge instead.
        let away = View::looking(
            [0.0, radius + 30.0, 40.0],
            [0.0, radius + 30.0, 80.0],
            [0.0, 1.0, 0.0],
            (800.0, 600.0),
            0.0,
        );
        assert!(matches!(
            mark(&away, &ground, radius, area, (1.0, 0.0), [200, 40, 40]),
            Marked::Arrow(..)
        ));
    }

    #[test]
    fn the_grace_shield_sits_over_the_avatar_and_only_on_the_picture() {
        let radius = 10_000.0;
        let ground = GroundFrame {
            origin: [0.0, radius, 0.0],
            ex: [1.0, 0.0, 0.0],
            up: [0.0, 1.0, 0.0],
            ey: [0.0, 0.0, 1.0],
        };
        let view = View::looking(
            [0.0, radius + 30.0, 40.0],
            [0.0, radius, 0.0],
            [0.0, 1.0, 0.0],
            (800.0, 600.0),
            0.0,
        );
        let area = Rect::new(0.0, 0.0, 800.0, 600.0);
        let s = shimmer(&view, &ground, radius, area, (1.0, 0.0), [200, 40, 40]).unwrap();
        // Centred over the avatar, a little up the screen, at least its smallest size.
        assert!((s.centre.0 - 400.0).abs() < 1.0 && s.centre.1 < 300.0);
        assert!(s.radius >= SHIELD_PIXELS * 0.99);
        // Turned away: nothing to draw.
        let away = View::looking(
            [0.0, radius + 30.0, 40.0],
            [0.0, radius + 30.0, 80.0],
            [0.0, 1.0, 0.0],
            (800.0, 600.0),
            0.0,
        );
        assert_eq!(
            shimmer(&away, &ground, radius, area, (1.0, 0.0), [200, 40, 40]),
            None
        );
    }
}
