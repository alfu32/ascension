// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The plain cockpit frame of the pilot's view (task 211): a few dark, flat-shaded struts and a
//! canopy bow around the edge of the picture, one shape for aircraft and one for spaceships, no
//! textures. It is drawn over the finished world and under the HUD by the default of
//! [`crate::RenderExtension::cockpit`]; an edition draws its own cockpit instead. The middle of
//! the picture stays clear for the reticle.

use raylib::prelude::{
    RaylibDraw, RaylibHandle, RaylibTextureModeExt, RaylibThread, RenderTexture2D, Vector2,
};

/// Which cockpit frames the pilot's view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CockpitKind {
    /// An aircraft's canopy: a bow across the top, two windscreen posts and the glare shield.
    Aircraft,
    /// A spaceship's viewport: a heavy frame with braced corners, two thin mullions and a
    /// console.
    Spaceship,
}

/// The cockpit to draw over one frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cockpit {
    /// Its shape.
    pub kind: CockpitKind,
    /// The picture of the world it frames, in pixels of the render target: x, y, width, height
    /// (between the HUD's top bar and its bottom panels while the HUD is shown).
    pub area: [f32; 4],
}

/// One flat-shaded piece of a cockpit frame: a convex polygon in pixels and its colour.
#[derive(Clone, Debug, PartialEq)]
pub struct CockpitPiece {
    /// RGBA.
    pub colour: [u8; 4],
    /// The corners, in order around the polygon.
    pub points: Vec<[f32; 2]>,
}

impl CockpitPiece {
    /// The piece as triangles, a fan from its first corner.
    pub fn triangles(&self) -> impl Iterator<Item = [[f32; 2]; 3]> + '_ {
        let first = self.points.first().copied().unwrap_or_default();
        self.points
            .windows(2)
            .skip(1)
            .map(move |pair| [first, pair[0], pair[1]])
    }
}

/// The frame in shadow (the canopy bow, the viewport's frame).
const SHADE: [u8; 4] = [30, 33, 38, 255];
/// Posts and mullions, a little more lit.
const POST: [u8; 4] = [42, 46, 53, 255];
/// The glare shield and the console, darkest.
const SHIELD: [u8; 4] = [20, 22, 26, 255];
/// The raised parts of the shield and the console.
const RAISED: [u8; 4] = [36, 39, 45, 255];
/// The thin lit edge along a frame's inner rim.
const EDGE: [u8; 4] = [74, 80, 92, 255];

/// Segments of the canopy bow's curve.
const BOW_SEGMENTS: usize = 24;

/// The pieces of `kind`'s frame over `area` (x, y, width, height in pixels), drawn in order.
pub fn cockpit_pieces(kind: CockpitKind, area: [f32; 4]) -> Vec<CockpitPiece> {
    match kind {
        CockpitKind::Aircraft => aircraft(area),
        CockpitKind::Spaceship => spaceship(area),
    }
}

fn piece(colour: [u8; 4], points: Vec<[f32; 2]>) -> CockpitPiece {
    CockpitPiece { colour, points }
}

/// A quad between two points, `thick` pixels across, square to the line between them.
fn bar(a: [f32; 2], b: [f32; 2], thick: f32, colour: [u8; 4]) -> CockpitPiece {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let length = dx.hypot(dy).max(1e-6);
    let (nx, ny) = (-dy / length * thick / 2.0, dx / length * thick / 2.0);
    piece(
        colour,
        vec![
            [a[0] + nx, a[1] + ny],
            [b[0] + nx, b[1] + ny],
            [b[0] - nx, b[1] - ny],
            [a[0] - nx, a[1] - ny],
        ],
    )
}

/// An aircraft's canopy: the bow arching across the top and down the sides, two windscreen
/// posts from the bow to the glare shield, and the shield along the bottom with its hood.
fn aircraft([x, y, w, h]: [f32; 4]) -> Vec<CockpitPiece> {
    let bottom = y + h;
    // The bow's inner rim: high in the middle, coming down at the sides.
    let rim = |t: f32| y + h * (0.05 + 0.24 * (2.0 * t - 1.0).powi(4));
    let edge = h * 0.007;
    let mut pieces = Vec::new();
    for i in 0..BOW_SEGMENTS {
        let (t0, t1) = (
            i as f32 / BOW_SEGMENTS as f32,
            (i + 1) as f32 / BOW_SEGMENTS as f32,
        );
        let (x0, x1) = (x + w * t0, x + w * t1);
        pieces.push(piece(
            SHADE,
            vec![[x0, y], [x1, y], [x1, rim(t1)], [x0, rim(t0)]],
        ));
        pieces.push(piece(
            EDGE,
            vec![
                [x0, rim(t0)],
                [x1, rim(t1)],
                [x1, rim(t1) + edge],
                [x0, rim(t0) + edge],
            ],
        ));
    }
    // The sides: the frame down from the bow's ends to the shield.
    let side = h * 0.035;
    let shield = bottom - h * 0.1;
    pieces.push(piece(
        SHADE,
        vec![
            [x, rim(0.0)],
            [x + side, rim(0.0)],
            [x + side * 1.6, shield],
            [x, shield],
        ],
    ));
    pieces.push(piece(
        SHADE,
        vec![
            [x + w - side, rim(1.0)],
            [x + w, rim(1.0)],
            [x + w, shield],
            [x + w - side * 1.6, shield],
        ],
    ));
    // The windscreen posts, from the bow down and in to the shield's hood.
    let post = h * 0.022;
    for (top, foot) in [(0.17, 0.36), (0.83, 0.64)] {
        pieces.push(bar(
            [x + w * top, rim(top) - post],
            [x + w * foot, shield - h * 0.04],
            post,
            POST,
        ));
    }
    // The glare shield along the bottom, and its hood over the instruments in the middle.
    pieces.push(piece(
        SHIELD,
        vec![[x, shield], [x + w, shield], [x + w, bottom], [x, bottom]],
    ));
    pieces.push(piece(
        RAISED,
        vec![
            [x + w * 0.34, shield],
            [x + w * 0.4, shield - h * 0.065],
            [x + w * 0.6, shield - h * 0.065],
            [x + w * 0.66, shield],
        ],
    ));
    pieces.push(piece(
        EDGE,
        vec![
            [x + w * 0.4, shield - h * 0.065],
            [x + w * 0.6, shield - h * 0.065],
            [x + w * 0.6, shield - h * 0.065 + edge],
            [x + w * 0.4, shield - h * 0.065 + edge],
        ],
    ));
    pieces
}

/// A spaceship's viewport: a heavy frame all round with braced corners, two thin mullions and
/// a console along the bottom.
fn spaceship([x, y, w, h]: [f32; 4]) -> Vec<CockpitPiece> {
    let (right, bottom) = (x + w, y + h);
    let (top_band, low_band, side_band) = (h * 0.07, h * 0.12, h * 0.06);
    let brace = h * 0.2;
    let edge = h * 0.007;
    let mut pieces = vec![
        piece(
            SHADE,
            vec![[x, y], [right, y], [right, y + top_band], [x, y + top_band]],
        ),
        piece(
            SHIELD,
            vec![
                [x, bottom - low_band],
                [right, bottom - low_band],
                [right, bottom],
                [x, bottom],
            ],
        ),
        piece(
            SHADE,
            vec![
                [x, y],
                [x + side_band, y],
                [x + side_band, bottom],
                [x, bottom],
            ],
        ),
        piece(
            SHADE,
            vec![
                [right - side_band, y],
                [right, y],
                [right, bottom],
                [right - side_band, bottom],
            ],
        ),
    ];
    // The braces across the corners of the window.
    let (inner_top, inner_bottom) = (y + top_band, bottom - low_band);
    let (inner_left, inner_right) = (x + side_band, right - side_band);
    for (cx, cy, sx, sy) in [
        (inner_left, inner_top, 1.0, 1.0),
        (inner_right, inner_top, -1.0, 1.0),
        (inner_left, inner_bottom, 1.0, -1.0),
        (inner_right, inner_bottom, -1.0, -1.0),
    ] {
        pieces.push(piece(
            POST,
            vec![[cx, cy], [cx + sx * brace, cy], [cx, cy + sy * brace]],
        ));
        pieces.push(bar(
            [cx + sx * brace, cy],
            [cx, cy + sy * brace],
            edge * 1.5,
            EDGE,
        ));
    }
    // Two thin mullions, well clear of the middle.
    let mullion = h * 0.014;
    for t in [0.24, 0.76] {
        pieces.push(bar(
            [x + w * t, inner_top],
            [x + w * t, inner_bottom],
            mullion,
            POST,
        ));
    }
    // The lit rim of the frame along the top of the window, and the console.
    pieces.push(piece(
        EDGE,
        vec![
            [inner_left, inner_top],
            [inner_right, inner_top],
            [inner_right, inner_top + edge],
            [inner_left, inner_top + edge],
        ],
    ));
    pieces.push(piece(
        RAISED,
        vec![
            [x + w * 0.3, inner_bottom],
            [x + w * 0.36, inner_bottom - h * 0.05],
            [x + w * 0.64, inner_bottom - h * 0.05],
            [x + w * 0.7, inner_bottom],
        ],
    ));
    pieces
}

/// Draws the community edition's cockpit frame over `image` (the default of
/// [`crate::RenderExtension::cockpit`]).
pub fn draw_cockpit(
    rl: &mut RaylibHandle,
    thread: &RaylibThread,
    image: &mut RenderTexture2D,
    cockpit: &Cockpit,
) {
    let pieces = cockpit_pieces(cockpit.kind, cockpit.area);
    let mut drawing = rl.begin_texture_mode(thread, image);
    // SAFETY: on the render thread inside a texture mode; the pieces' corners go either way
    // round, so culling is off while they are drawn and back on after.
    unsafe { raylib::ffi::rlDisableBackfaceCulling() };
    for piece in &pieces {
        let [r, g, b, a] = piece.colour;
        let colour = raylib::prelude::Color::new(r, g, b, a);
        for [p, q, s] in piece.triangles() {
            drawing.draw_triangle(
                Vector2::new(p[0], p[1]),
                Vector2::new(q[0], q[1]),
                Vector2::new(s[0], s[1]),
                colour,
            );
        }
    }
    // SAFETY: as above; the batch is drawn before culling comes back on.
    unsafe {
        raylib::ffi::rlDrawRenderBatchActive();
        raylib::ffi::rlEnableBackfaceCulling();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether `p` lies inside the triangle `t` (either way round).
    fn inside(t: [[f32; 2]; 3], p: [f32; 2]) -> bool {
        let side = |a: [f32; 2], b: [f32; 2]| {
            (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
        };
        let (d0, d1, d2) = (side(t[0], t[1]), side(t[1], t[2]), side(t[2], t[0]));
        (d0 >= 0.0 && d1 >= 0.0 && d2 >= 0.0) || (d0 <= 0.0 && d1 <= 0.0 && d2 <= 0.0)
    }

    fn area_of(t: [[f32; 2]; 3]) -> f32 {
        ((t[1][0] - t[0][0]) * (t[2][1] - t[0][1]) - (t[2][0] - t[0][0]) * (t[1][1] - t[0][1]))
            .abs()
            / 2.0
    }

    #[test]
    fn each_frame_keeps_to_the_edges_and_leaves_the_middle_clear() {
        let area = [0.0, 60.0, 1600.0, 600.0];
        let mut shapes = Vec::new();
        for kind in [CockpitKind::Aircraft, CockpitKind::Spaceship] {
            let pieces = cockpit_pieces(kind, area);
            assert!(pieces.len() >= 5, "{kind:?}: a few struts and a bow");
            let triangles: Vec<_> = pieces.iter().flat_map(CockpitPiece::triangles).collect();
            // Every corner within the picture of the world.
            for t in &triangles {
                for p in t {
                    assert!((area[0] - 1.0..=area[0] + area[2] + 1.0).contains(&p[0]));
                    assert!((area[1] - 1.0..=area[1] + area[3] + 1.0).contains(&p[1]));
                }
            }
            // The middle, where the reticle rests, and a good part around it are clear.
            for (dx, dy) in [
                (0.0, 0.0),
                (-200.0, 0.0),
                (200.0, 0.0),
                (0.0, -120.0),
                (0.0, 120.0),
            ] {
                let p = [area[0] + area[2] / 2.0 + dx, area[1] + area[3] / 2.0 + dy];
                assert!(
                    triangles.iter().all(|t| !inside(*t, p)),
                    "{kind:?} covers {p:?}"
                );
            }
            // A frame, not a wall: under a third of the picture.
            let covered: f32 = triangles.iter().map(|t| area_of(*t)).sum();
            assert!(
                covered < area[2] * area[3] / 3.0,
                "{kind:?} covers {covered}"
            );
            assert!(
                covered > area[2] * area[3] / 20.0,
                "{kind:?} covers {covered}"
            );
            // Dark and flat: no textures, opaque dark colours.
            for p in &pieces {
                assert_eq!(p.colour[3], 255);
                assert!(p.colour[..3].iter().all(|c| *c < 100));
            }
            shapes.push(pieces);
        }
        assert_ne!(
            shapes[0], shapes[1],
            "one shape for aircraft, one for spaceships"
        );
    }
}
