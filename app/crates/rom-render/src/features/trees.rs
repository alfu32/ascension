// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The trees of the forest generators (task 204): broadleaf trees and conifers (spruce and pine)
//! at three levels of detail, and the share of conifers on a forest tile by latitude and height.
//! Every level of one variant draws the same random numbers in the same order, so its trees
//! stand in the same places with the same sizes, colours and lean whatever the detail; what only
//! the close level shows (leaf masses, branches, limbs) comes from each tree's own seed.

use std::f32::consts::{PI, TAU};

use super::{
    MeshBuilder, Rng, add, add_clump, add_trunk, cross, icosphere, mix3, normalize, rgba, scale,
    sub, value_noise,
};
use crate::looks::{ObjectLook, Program};
use crate::terrain::RELIEF;

/// How finely a tree is built.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Detail {
    /// The coarse shape, for distant instances and the shadow map.
    Far,
    /// The mid-range shape.
    Near,
    /// Leaf masses, layered branches and limbs, for instances close to the eye.
    Close,
}

impl Detail {
    fn fine(self) -> bool {
        self != Self::Far
    }
}

/// Bark when the look gives none.
const DEFAULT_BARK: [f32; 3] = [0.36, 0.26, 0.19];
/// The orange-brown of a pine's upper trunk, mixed into the look's bark.
const PINE_BARK: [f32; 3] = [0.58, 0.35, 0.22];
/// Share of the conifers at a forest's edge that are pines rather than spruces.
const PINE_SHARE: f32 = 0.3;
/// Largest lean of a tree, as a shear per tile of height.
const MAX_LEAN: f32 = 0.06;
/// The golden angle, for spreading leaf masses and branches round a crown.
const GOLDEN_ANGLE: f32 = 2.399_963;

fn smoothstep(low: f32, high: f32, x: f32) -> f32 {
    let t = ((x - low) / (high - low)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The latitudes (degrees) over which conifers take most of a forest (the first two) and the
/// rest of it (the last two); the climate's GLSL mirrors [`conifer_share`] with them.
pub(crate) const CONIFER_LATITUDES: [f32; 3] = [18.0, 52.0, 70.0];
/// Share of the conifers that comes with the first band of [`CONIFER_LATITUDES`].
pub(crate) const CONIFER_LOW: f32 = 0.85;
/// The heights, as shares of the relief, over which high ground turns to conifers.
pub(crate) const CONIFER_HEIGHTS: [f32; 2] = [0.2, 0.5];

/// Share of conifers among the trees of a forest tile at `latitude_deg` (either hemisphere) and
/// `height` tiles above sea level: none in the lowlands at the equator, most beyond about 50°,
/// all near the poles; mountain slopes and high plateaus raise it at any latitude.
pub(crate) fn conifer_share(latitude_deg: f32, height: f32) -> f32 {
    let latitude = latitude_deg.abs();
    let [l0, l1, l2] = CONIFER_LATITUDES;
    let by_latitude = CONIFER_LOW * smoothstep(l0, l1, latitude)
        + (1.0 - CONIFER_LOW) * smoothstep(l1, l2, latitude);
    let [h0, h1] = CONIFER_HEIGHTS;
    let by_height = smoothstep(h0 * RELIEF, h1 * RELIEF, height);
    1.0 - (1.0 - by_latitude) * (1.0 - by_height)
}

/// Bits of a foliage vertex's alpha above its program id (task 228): the tree's key (two bits,
/// [`LEAF_KEY_SHIFT`]), which picks its autumn colour and timing, and whether it is evergreen
/// ([`EVERGREEN_BIT`]): the object program keeps such leaves green all year.
pub(crate) const LEAF_KEY_SHIFT: u32 = 5;
/// See [`LEAF_KEY_SHIFT`].
pub(crate) const EVERGREEN_BIT: u8 = 0x80;

/// The bits [`LEAF_KEY_SHIFT`] describes for `tree`'s leaves.
fn leaf_bits(tree: &Tree) -> u8 {
    let key = ((tree.seed >> 29) & 3) as u8;
    (key << LEAF_KEY_SHIFT) | if tree.evergreen { EVERGREEN_BIT } else { 0 }
}

/// How many of the `count` trees of forest tile `tile` are conifers at conifer share `share`:
/// each tree is drawn on its own from the map seed and the tile, so every player sees the same
/// forest.
pub(crate) fn conifers_on_tile(seed: u64, tile: usize, share: f32, count: u32) -> u32 {
    let mut rng = Rng::new(seed, 0xc0f1_0000_0000 + tile as u64);
    (0..count).filter(|_| rng.unit() < share).count() as u32
}

/// The needle colours of a forest whose leaves wear `colours`: darker and bluer, the second a
/// little lighter for the shoot tips.
fn needles(colours: [[f32; 3]; 2]) -> [[f32; 3]; 2] {
    let shift = |c: [f32; 3]| [c[0] * 0.5, c[1] * 0.8, c[2] * 0.9 + 0.08];
    [shift(colours[0]), shift(mix3(colours[0], colours[1], 0.4))]
}

/// `colour` turned a little towards yellow (`hue` > 0) or blue (`hue` < 0).
fn hued(colour: [f32; 3], hue: f32) -> [f32; 3] {
    [
        colour[0] * (1.0 + 0.1 * hue),
        colour[1] * (1.0 + 0.03 * hue),
        colour[2] * (1.0 - 0.14 * hue),
    ]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Species {
    Broadleaf,
    Spruce,
    Pine,
}

/// One tree of a tile, in the tile's local frame.
#[derive(Clone, Copy, Debug)]
struct Tree {
    species: Species,
    /// Foot of the trunk.
    x: f32,
    z: f32,
    /// Height where the crown starts.
    base: f32,
    /// Height of the crown's top.
    top: f32,
    /// Crown radius across.
    radius: f32,
    /// Vertical radius of a broadleaf crown.
    half: f32,
    /// Trunk top, radius and bark, for a tree whose trunk shows.
    trunk: Option<(f32, f32, [f32; 3])>,
    /// Leaf colour and the lighter colour of the outer leaves or shoot tips.
    tone: [f32; 3],
    /// Whether its leaves stay green all year (conifers, and the undergrowth of a forest of
    /// mostly conifers).
    evergreen: bool,
    tip: [f32; 3],
    /// Shear per tile of height along x and z.
    lean: [f32; 2],
    /// Seed of the decoration only the close level shows.
    seed: u64,
    /// What it is in its forest, which decides what the close level adds.
    role: Role,
    /// How far a broadleaf crown's middle stands out from the trunk towards local +x (the open
    /// ground beside a forest's edge), in tiles.
    shift: f32,
    /// Height of the lowest leaves of an edge tree's bough on the open side (0 for none).
    bough: f32,
}

/// What a tree is in its forest (task 231).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    /// A tree at a forest's edge: a crown from about half its height that stands out towards the
    /// open ground (local +x), where a bough carries its leaves down nearly to the ground.
    Edge,
    /// A tall tree inside a forest: a bare trunk under a crown high in the closed canopy.
    Inner,
    /// The roof that closes a canopy between its crowns: no branches or leaf masses.
    Roof,
    /// A shrub or sapling of the understorey: one low clump, coarse but up close.
    Shrub,
}

impl Tree {
    /// Middle of a broadleaf crown.
    fn crown_centre(&self) -> [f32; 3] {
        [self.x + self.shift, (self.base + self.top) * 0.5, self.z]
    }

    /// Outward normal of the crown's envelope at `p`, for lighting the crown as one body.
    fn crown_normal(&self, p: [f32; 3]) -> [f32; 3] {
        match self.species {
            Species::Broadleaf => {
                let centre = self.crown_centre();
                let radii = [self.radius, self.half, self.radius];
                normalize([0, 1, 2].map(|k| (p[k] - centre[k]) / (radii[k] * radii[k])))
            }
            Species::Spruce | Species::Pine => {
                let (dx, dz) = (p[0] - self.x, p[2] - self.z);
                let across = (dx * dx + dz * dz).sqrt();
                if across < 1e-4 {
                    return [0.0, 1.0, 0.0];
                }
                let height = (self.top - self.base).max(1e-3);
                let slope = if self.species == Species::Pine {
                    0.9
                } else {
                    self.radius / height + 0.25
                };
                normalize([dx / across, slope, dz / across])
            }
        }
    }
}

/// Adds `tree` at `detail`, leaning it about its foot.
fn build_tree(mesh: &mut MeshBuilder, tree: &Tree, detail: Detail) {
    let first = mesh.positions.len();
    match tree.species {
        Species::Broadleaf => broadleaf(mesh, tree, detail),
        Species::Spruce | Species::Pine => conifer(mesh, tree, detail),
    }
    let bits = leaf_bits(tree);
    for c in &mut mesh.colors[first..] {
        if c[3] == Program::Foliage.id() as u8 {
            c[3] |= bits;
        }
    }
    for p in &mut mesh.positions[first..] {
        let height = p[1].max(0.0);
        p[0] += tree.lean[0] * height;
        p[2] += tree.lean[1] * height;
    }
}

/// Adds a limb through `points`, `radii` thick there and `sides` faces round, smooth-shaded,
/// each ring in its colour of `colours`.
fn add_limb(
    mesh: &mut MeshBuilder,
    points: &[[f32; 3]],
    radii: &[f32],
    colours: &[[f32; 3]],
    sides: usize,
) {
    let last = points.len() - 1;
    let axis = normalize(sub(points[last], points[0]));
    let helper = if axis[1].abs() < 0.9 {
        [0.0, 1.0, 0.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let u = normalize(cross(axis, helper));
    let v = cross(axis, u);
    let rings: Vec<Vec<u16>> = points
        .iter()
        .zip(radii)
        .zip(colours)
        .map(|((p, r), c)| {
            (0..sides)
                .map(|k| {
                    let a = k as f32 / sides as f32 * TAU;
                    let radial = add(scale(u, a.cos()), scale(v, a.sin()));
                    let shade = 0.88 + 0.12 * ((k % 2) as f32);
                    mesh.vertex(
                        add(*p, scale(radial, *r)),
                        rgba(scale(*c, shade), Program::Bark),
                        Some(radial),
                    )
                })
                .collect()
        })
        .collect();
    for pair in rings.windows(2) {
        for k in 0..sides {
            let next = (k + 1) % sides;
            let a = (k as f32 + 0.5) / sides as f32 * TAU;
            let outward = add(scale(u, a.cos()), scale(v, a.sin()));
            let (a0, a1, b0, b1) = (pair[0][k], pair[0][next], pair[1][k], pair[1][next]);
            mesh.triangle(a0, a1, b1, outward);
            mesh.triangle(a0, b1, b0, outward);
        }
    }
}

/// Adds a leaf mass of a close crown: a lumpy sphere whose normals lean towards the crown's
/// envelope, so the crown is lit as one body with its masses in relief.
fn add_mass(
    mesh: &mut MeshBuilder,
    rng: &mut Rng,
    tree: &Tree,
    centre: [f32; 3],
    radii: [f32; 3],
    colour: [f32; 3],
) {
    let (dirs, faces) = icosphere(true);
    let noise_seed = rng.next();
    let first = mesh.positions.len() as u16;
    for d in &dirs {
        let lump = 0.8 + 0.36 * value_noise(noise_seed, scale(*d, 2.6));
        let p = [0, 1, 2].map(|k| centre[k] + d[k] * radii[k] * lump);
        let normal = normalize(add(scale(*d, 0.4), scale(tree.crown_normal(p), 0.6)));
        let shade = 0.74 + 0.3 * (d[1] * 0.5 + 0.5) + 0.12 * (lump - 1.0);
        mesh.vertex(
            p,
            rgba(scale(colour, shade), Program::Foliage),
            Some(normal),
        );
    }
    for [a, b, c] in faces {
        let outward = add(add(dirs[a], dirs[b]), dirs[c]);
        mesh.triangle(
            first + a as u16,
            first + b as u16,
            first + c as u16,
            [0, 1, 2].map(|k| outward[k] * radii[k]),
        );
    }
}

/// Sides of a plain trunk at `detail`: fewer far away, where a trunk is a few pixels wide.
fn trunk_sides(detail: Detail) -> usize {
    if detail == Detail::Far { 4 } else { 6 }
}

/// The bough of an edge tree on its open side (local +x), from its lowest leaves up into its
/// crown: a forest's mantle is full down low where it meets open ground (task 231).
fn bough(mesh: &mut MeshBuilder, rng: &mut Rng, tree: &Tree, detail: Detail) {
    if tree.bough <= 0.0 {
        return;
    }
    let r = tree.radius;
    let (low, high) = (tree.bough, tree.base + tree.half * 0.5);
    let centre = [tree.x + tree.shift + r * 0.6, (low + high) * 0.5, tree.z];
    // The clump's lumps reach about a tenth beyond its radii.
    let radii = [r * 0.65, (high - low) * 0.5 / 1.1, r * 0.85];
    let tone = scale(tree.tone, 0.94);
    // Fine up close only: further away it is one lump among the crowns of the edge.
    let fine = detail == Detail::Close;
    add_clump(mesh, rng, centre, radii, tone, Program::Foliage, fine);
}

/// A broadleaf tree: a trunk and one lumpy crown; up close a tapered, slightly bent trunk with
/// a few branches and a crown of leaf masses round a core.
fn broadleaf(mesh: &mut MeshBuilder, tree: &Tree, detail: Detail) {
    let centre = tree.crown_centre();
    let radii = [tree.radius, tree.half, tree.radius];
    let mut own = Rng::new(tree.seed, 1);
    let decorated = detail == Detail::Close && matches!(tree.role, Role::Edge | Role::Inner);
    if !decorated {
        if let Some((height, radius, bark)) = tree.trunk {
            let sides = trunk_sides(detail);
            add_trunk(mesh, [tree.x, -0.25, tree.z], height, radius, bark, sides);
        }
        let fine = if tree.role == Role::Shrub {
            detail == Detail::Close
        } else {
            detail.fine()
        };
        add_clump(
            mesh,
            &mut own,
            centre,
            radii,
            tree.tone,
            Program::Foliage,
            fine,
        );
        bough(mesh, &mut own, tree, detail);
        return;
    }
    let mut deco = Rng::new(tree.seed, 2);
    if let Some((height, radius, bark)) = tree.trunk {
        let bend = [deco.range(-1.0, 1.0), deco.range(-1.0, 1.0)].map(|b| b * radius * 0.8);
        let at = |t: f32, y: f32| [tree.x + bend[0] * t * t, y, tree.z + bend[1] * t * t];
        add_limb(
            mesh,
            &[
                at(0.0, -0.25),
                at(0.1, 0.03),
                at(0.6, height * 0.6),
                at(1.0, height),
            ],
            &[radius * 1.35, radius * 1.1, radius * 0.8, radius * 0.45],
            &[scale(bark, 0.8), bark, bark, scale(bark, 1.05)],
            8,
        );
        let branches = 3 + deco.below(2);
        let phase = deco.range(0.0, TAU);
        for b in 0..branches {
            let azimuth = phase + b as f32 * TAU / branches as f32 + deco.range(-0.4, 0.4);
            let rise = deco.range(0.55, 0.95);
            let from = tree.base * deco.range(0.72, 0.95);
            let length = tree.radius * deco.range(0.7, 0.95);
            let dir = [
                azimuth.cos() * rise.cos(),
                rise.sin(),
                azimuth.sin() * rise.cos(),
            ];
            let start = [tree.x, from, tree.z];
            let mid = add(
                add(start, scale(dir, length * 0.5)),
                [0.0, length * 0.06, 0.0],
            );
            let end = add(start, scale(dir, length));
            add_limb(
                mesh,
                &[start, mid, end],
                &[radius * 0.42, radius * 0.28, radius * 0.12],
                &[bark; 3],
                5,
            );
        }
    }
    add_clump(
        mesh,
        &mut own,
        centre,
        scale(radii, 0.84),
        scale(tree.tone, 0.92),
        Program::Foliage,
        true,
    );
    bough(mesh, &mut own, tree, detail);
    // A crown in a closed canopy shows its top and, from under it, its underside: a few masses
    // fewer than a crown in the open, fewer below its middle.
    let (masses, reach) = if tree.role == Role::Edge {
        (7 + deco.below(3), 1.45)
    } else {
        (6 + deco.below(2), 1.3)
    };
    let phase = deco.range(0.0, TAU);
    for m in 0..masses {
        // A spiral over the crown from the top down, none straight under.
        let t = (m as f32 + 0.5) / masses as f32;
        let y = 1.0 - reach * t;
        let ring = (1.0 - y * y).max(0.0).sqrt();
        let a = phase + m as f32 * GOLDEN_ANGLE + deco.range(-0.2, 0.2);
        let dir = [ring * a.cos(), y, ring * a.sin()];
        let size = tree.radius * deco.range(0.42, 0.55);
        let at = [0, 1, 2].map(|k| centre[k] + dir[k] * radii[k] * 0.62);
        let tone = mix3(
            tree.tone,
            tree.tip,
            (deco.range(0.0, 0.25) + 0.1 * y.max(0.0)).min(1.0),
        );
        add_mass(mesh, &mut deco, tree, at, [size, size * 0.82, size], tone);
    }
}

/// One tier of a conifer crown: its rim's height and radius and its tip's height.
#[derive(Clone, Copy)]
struct Tier {
    rim: f32,
    radius: f32,
    apex: f32,
}

/// The tiers of `tree`'s crown, bottom first: rims on one envelope whatever their number, so
/// the levels of detail share a silhouette.
fn tiers(tree: &Tree, count: usize) -> Vec<Tier> {
    let height = tree.top - tree.base;
    (0..count)
        .map(|i| {
            let f = i as f32;
            if tree.species == Species::Pine {
                // A flat, wide crown of a few layers high on a bare trunk.
                let step = height / (count as f32 + 0.5);
                Tier {
                    rim: tree.base + step * f,
                    radius: tree.radius * (1.0 - 0.45 * f / count as f32),
                    apex: tree.base + step * (f + 1.5),
                }
            } else {
                // A narrow cone: every rim touches the line from the widest rim to the top.
                let step = height / (count as f32 + 0.6);
                Tier {
                    rim: tree.base + step * f,
                    radius: tree.radius * (1.0 - f * step / height),
                    apex: tree.base + step * (f + 1.6),
                }
            }
        })
        .collect()
}

/// Adds one cone tier: a jagged or plain rim drooping a little, a tip, and a darker underside.
fn add_tier(
    mesh: &mut MeshBuilder,
    tree: &Tree,
    tier: Tier,
    segments: usize,
    jag: f32,
    shade: f32,
    phase: f32,
) {
    let droop = (tier.apex - tier.rim) * 0.18;
    let apex_point = [tree.x, tier.apex, tree.z];
    let tip_colour = scale(mix3(tree.tone, tree.tip, 0.55), shade);
    let apex = mesh.vertex(
        apex_point,
        rgba(scale(tree.tone, shade * 1.05), Program::Foliage),
        Some([0.0, 1.0, 0.0]),
    );
    let mut rim = Vec::with_capacity(segments);
    let mut under = Vec::with_capacity(segments);
    for s in 0..segments {
        let a = phase + s as f32 / segments as f32 * TAU;
        let out = if s % 2 == 0 { 1.0 + jag } else { 1.0 - jag };
        let p = [
            tree.x + a.cos() * tier.radius * out,
            tier.rim - droop * out,
            tree.z + a.sin() * tier.radius * out,
        ];
        let normal = tree.crown_normal(p);
        rim.push(mesh.vertex(p, rgba(tip_colour, Program::Foliage), Some(normal)));
        under.push(mesh.vertex(
            p,
            rgba(scale(tree.tone, shade * 0.55), Program::Foliage),
            Some(normalize(add(normal, [0.0, -1.2, 0.0]))),
        ));
    }
    let hub = mesh.vertex(
        [tree.x, tier.rim + (tier.apex - tier.rim) * 0.3, tree.z],
        rgba(scale(tree.tone, shade * 0.45), Program::Foliage),
        Some([0.0, -1.0, 0.0]),
    );
    for s in 0..segments {
        let t = (s + 1) % segments;
        let a = phase + (s as f32 + 0.5) / segments as f32 * TAU;
        let side = [a.cos(), 0.0, a.sin()];
        mesh.triangle(apex, rim[s], rim[t], add(side, [0.0, 0.4, 0.0]));
        mesh.triangle(
            hub,
            under[t],
            under[s],
            add(scale(side, 0.3), [0.0, -1.0, 0.0]),
        );
    }
}

/// Adds the drooping branch sprays of one close tier round a dark core.
fn add_sprays(mesh: &mut MeshBuilder, deco: &mut Rng, tree: &Tree, tier: Tier, shade: f32) {
    let step = tier.apex - tier.rim;
    let pine = tree.species == Species::Pine;
    // The core keeps the light from showing through between the sprays.
    let core = Tier {
        rim: tier.rim + step * 0.15,
        radius: tier.radius * 0.55,
        apex: tier.apex - step * 0.1,
    };
    add_tier(mesh, tree, core, 6, 0.0, shade * 0.7, deco.range(0.0, TAU));
    let sprays = deco.below(3) as usize + if pine { 9 } else { 8 };
    let phase = deco.range(0.0, TAU);
    let droop = step * if pine { 0.12 } else { 0.3 };
    for j in 0..sprays {
        let a = phase + j as f32 * TAU / sprays as f32 + deco.range(-0.15, 0.15);
        let dir = [a.cos(), 0.0, a.sin()];
        let side = [-a.sin(), 0.0, a.cos()];
        let length = tier.radius * deco.range(0.9, 1.1);
        let root = [tree.x, tier.apex - step * 0.55, tree.z];
        let tip = [
            tree.x + dir[0] * length,
            tier.rim - droop,
            tree.z + dir[2] * length,
        ];
        let along = |t: f32| [0, 1, 2].map(|k| root[k] + (tip[k] - root[k]) * t);
        let ridge = add(along(0.55), [0.0, step * 0.16, 0.0]);
        let half = length * (PI / sprays as f32).sin() * 1.4;
        let flank = add(along(0.5), [0.0, -step * 0.05, 0.0]);
        let left = add(flank, scale(side, half));
        let right = add(flank, scale(side, -half));
        let below = add(along(0.45), [0.0, -step * 0.28, 0.0]);
        let tone = scale(
            mix3(tree.tone, tree.tip, deco.range(0.0, 0.35)),
            shade * deco.range(0.92, 1.08),
        );
        let lift = [0.0, 0.6, 0.0];
        let top = |mesh: &mut MeshBuilder, p: [f32; 3], colour: [f32; 3], tilt: [f32; 3]| {
            let normal = normalize(add(add(tree.crown_normal(p), lift), tilt));
            mesh.vertex(p, rgba(colour, Program::Foliage), Some(normal))
        };
        let r = top(mesh, root, scale(tone, 0.62), [0.0; 3]);
        let m = top(mesh, ridge, tone, [0.0; 3]);
        let l = top(mesh, left, scale(tone, 0.9), scale(side, 0.5));
        let rr = top(mesh, right, scale(tone, 0.9), scale(side, -0.5));
        let t = top(mesh, tip, mix3(tone, tree.tip, 0.6), [0.0; 3]);
        let down = normalize(add(dir, [0.0, -2.0, 0.0]));
        let u = mesh.vertex(below, rgba(scale(tone, 0.45), Program::Foliage), Some(down));
        let ru = mesh.vertex(root, rgba(scale(tone, 0.4), Program::Foliage), Some(down));
        let lu = mesh.vertex(left, rgba(scale(tone, 0.5), Program::Foliage), Some(down));
        let rru = mesh.vertex(right, rgba(scale(tone, 0.5), Program::Foliage), Some(down));
        let tu = mesh.vertex(tip, rgba(scale(tone, 0.55), Program::Foliage), Some(down));
        let up = add(scale(dir, 0.3), [0.0, 1.0, 0.0]);
        mesh.triangle(r, l, m, up);
        mesh.triangle(r, m, rr, up);
        mesh.triangle(l, t, m, up);
        mesh.triangle(m, t, rr, up);
        let under = add(scale(dir, 0.3), [0.0, -1.0, 0.0]);
        mesh.triangle(ru, u, lu, under);
        mesh.triangle(ru, rru, u, under);
        mesh.triangle(lu, u, tu, under);
        mesh.triangle(u, rru, tu, under);
    }
}

/// A conifer: a narrow cone of tiers (spruce) or a flat crown high on a bare trunk (pine); up
/// close, layered drooping branches round a dark core on a tapered trunk.
fn conifer(mesh: &mut MeshBuilder, tree: &Tree, detail: Detail) {
    let pine = tree.species == Species::Pine;
    let height = tree.top - tree.base;
    let mut deco = Rng::new(tree.seed, 3);
    if let Some((trunk_top, radius, bark)) = tree.trunk {
        if detail == Detail::Close {
            let upper = if pine {
                mix3(bark, PINE_BARK, 0.6)
            } else {
                bark
            };
            let top = if pine {
                tree.base + height * 0.6
            } else {
                tree.top - height * 0.15
            };
            let foot = |y: f32| [tree.x, y, tree.z];
            add_limb(
                mesh,
                &[foot(-0.25), foot(0.03), foot((top + 0.03) * 0.5), foot(top)],
                &[radius * 1.4, radius * 1.15, radius * 0.75, radius * 0.3],
                &[scale(bark, 0.8), bark, mix3(bark, upper, 0.5), upper],
                7,
            );
            if pine {
                // A few bare limbs climb from the trunk into the flat crown.
                let limbs = 3 + deco.below(2);
                let phase = deco.range(0.0, TAU);
                for b in 0..limbs {
                    let azimuth = phase + b as f32 * TAU / limbs as f32 + deco.range(-0.3, 0.3);
                    let from = tree.base + height * deco.range(0.05, 0.35);
                    let length = tree.radius * deco.range(0.55, 0.8);
                    let rise = deco.range(0.3, 0.6);
                    let dir = [
                        azimuth.cos() * rise.cos(),
                        rise.sin(),
                        azimuth.sin() * rise.cos(),
                    ];
                    let start = foot(from);
                    add_limb(
                        mesh,
                        &[start, add(start, scale(dir, length))],
                        &[radius * 0.45, radius * 0.15],
                        &[upper; 2],
                        5,
                    );
                }
            }
        } else {
            let sides = trunk_sides(detail);
            add_trunk(
                mesh,
                [tree.x, -0.25, tree.z],
                trunk_top,
                radius,
                bark,
                sides,
            );
        }
    }
    let count = match (detail, pine) {
        (Detail::Far, false) => 3,
        (Detail::Near, false) => 4,
        (Detail::Close, false) => 7,
        (Detail::Far | Detail::Near, true) => 2,
        (Detail::Close, true) => 3,
    };
    let layout = tiers(tree, count);
    let mut phase_rng = Rng::new(tree.seed, 4);
    for (i, tier) in layout.into_iter().enumerate() {
        // Lower tiers in their own shadow, the top in the light.
        let shade = 0.82 + 0.25 * i as f32 / count.max(2) as f32;
        let phase = phase_rng.range(0.0, TAU);
        match detail {
            Detail::Far => add_tier(mesh, tree, tier, 6, 0.0, shade, phase),
            Detail::Near => add_tier(mesh, tree, tier, 8, 0.1, shade, phase),
            Detail::Close => add_sprays(mesh, &mut deco, tree, tier, shade),
        }
    }
}

/// The mesh of one tile's trees at `detail`.
fn finish(trees: &[Tree], detail: Detail) -> crate::terrain::ChunkMesh {
    let mut mesh = MeshBuilder::default();
    for tree in trees {
        build_tree(&mut mesh, tree, detail);
    }
    mesh.finish()
}

/// Shares of an inner tree's height at which its crown starts, the lowest and the highest draw
/// (task 231); never below the look's bare trunk, raised by the same draw.
const INNER_CROWN_BASE: [f32; 2] = [0.55, 0.66];
/// Trunk radius at the foot of a forest tree, as a share of its look's height.
const TRUNK_SHARE: f32 = 0.011;
/// Height in tiles under which the understorey of a closed canopy stays: its shrubs and
/// saplings, the only leaves between the forest floor and the canopy.
pub(crate) const UNDERSTOREY_TOP: f32 = 0.4;

/// A tile inside a forest (task 231): `count` tall trees on bare trunks whose crowns start high
/// (from the look's trunk height, at least) and reach beyond the tile into their neighbours', a
/// roof between them that closes the canopy, and a low shrub on about every other tile's floor
/// under it; the first `conifers` trees are spruces.
pub(super) fn forest_centre(
    look: &ObjectLook,
    rng: &mut Rng,
    detail: Detail,
    conifers: u32,
) -> crate::terrain::ChunkMesh {
    let count = look.count.max(1);
    let colours = [look.material.colour, look.material.colour_alt];
    let needle = needles(colours);
    let share = conifers.min(count) as f32 / count as f32;
    let (bare, bark) = look
        .trunk
        .unwrap_or((look.height * INNER_CROWN_BASE[0], DEFAULT_BARK));
    let mut trees = Vec::with_capacity(count as usize + 3);
    // The roof spans the tile between the crowns, its underside above theirs and its top under
    // theirs (lower under conifers, whose tips stand out of it); under conifers it is darker.
    let roof_tone = mix3(
        mix3(colours[0], colours[1], 0.15),
        scale(needle[0], 0.85),
        share,
    );
    let roof_low = bare + (look.height - bare) * 0.25;
    let roof_high = (look.height * (0.9 - 0.12 * share)).max(roof_low + 0.2);
    trees.push(Tree {
        species: Species::Broadleaf,
        x: 0.0,
        z: 0.0,
        base: roof_low,
        top: roof_high,
        radius: 0.62,
        half: (roof_high - roof_low) * 0.5,
        trunk: None,
        tone: roof_tone,
        evergreen: share > 0.5,
        tip: mix3(roof_tone, colours[1], 0.3),
        lean: [0.0; 2],
        seed: rng.next(),
        role: Role::Roof,
        shift: 0.0,
        bough: 0.0,
    });
    for i in 0..count {
        let angle = (i as f32 + rng.range(-0.3, 0.3)) / count as f32 * TAU;
        let spread = rng.range(0.15, 0.32);
        let size = rng.range(0.85, 1.15);
        let dy = rng.range(-0.12, 0.08);
        let tone_mix = rng.range(0.0, 0.55);
        let hue = rng.range(-1.0, 1.0);
        let seed = rng.next();
        let lift = rng.range(INNER_CROWN_BASE[0], INNER_CROWN_BASE[1]);
        let (x, z) = (angle.cos() * spread, angle.sin() * spread);
        // Trees of one stand grow to about one height; the bigger crowns a little higher.
        let tall = 0.92 + 0.08 * size;
        let tree = if i < conifers {
            let top = look.height * 1.05 * tall + dy;
            let base = (top * lift)
                .max(bare * lift / INNER_CROWN_BASE[0])
                .min(top - 0.5);
            Tree {
                species: Species::Spruce,
                x,
                z,
                base,
                top,
                radius: look.radius * 0.66 * size,
                half: 0.0,
                trunk: Some((
                    base + (top - base) * 0.3,
                    TRUNK_SHARE * look.height * size,
                    bark,
                )),
                tone: hued(mix3(needle[0], needle[1], tone_mix * 0.5), hue * 0.6),
                evergreen: true,
                tip: hued(needle[1], hue * 0.6),
                lean: [0.0; 2],
                seed,
                role: Role::Inner,
                shift: 0.0,
                bough: 0.0,
            }
        } else {
            let top = look.height * tall + dy;
            let base = (top * lift)
                .max(bare * lift / INNER_CROWN_BASE[0])
                .min(top - 0.5);
            Tree {
                species: Species::Broadleaf,
                x,
                z,
                base,
                top,
                radius: look.radius * size,
                half: (top - base) * 0.5,
                trunk: Some((
                    base + (top - base) * 0.45,
                    TRUNK_SHARE * look.height * size,
                    bark,
                )),
                tone: hued(mix3(colours[0], colours[1], tone_mix), hue),
                evergreen: false,
                tip: hued(colours[1], hue),
                lean: [0.0; 2],
                seed,
                role: Role::Inner,
                shift: 0.0,
                bough: 0.0,
            }
        };
        trees.push(tree);
    }
    // A sparse understorey: a dark shrub or sapling on about every other tile's floor, not drawn
    // far away.
    let shrub_tone = scale(roof_tone, 0.72);
    {
        let present = rng.unit() < 0.5;
        let (x, z) = (rng.range(-0.4, 0.4), rng.range(-0.4, 0.4));
        let top = UNDERSTOREY_TOP * rng.range(0.4, 0.82);
        let radius = rng.range(0.08, 0.14);
        let seed = rng.next();
        if present && detail != Detail::Far {
            trees.push(Tree {
                species: Species::Broadleaf,
                x,
                z,
                base: -0.05,
                top,
                radius,
                half: (top + 0.05) * 0.5,
                trunk: None,
                tone: shrub_tone,
                evergreen: share > 0.5,
                tip: mix3(shrub_tone, colours[1], 0.2),
                lean: [0.0; 2],
                seed,
                role: Role::Shrub,
                shift: 0.0,
                bough: 0.0,
            });
        }
    }
    finish(&trees, detail)
}

/// A tile at the edge of a forest: `count` trees whose trunks show under their crowns; the first
/// `conifers` are spruces or pines. Its open ground lies towards local +x (task 231): the
/// broadleaf crowns stand out and hang lower on that side, lowest on the trees nearest to it.
pub(super) fn forest_edge(
    look: &ObjectLook,
    rng: &mut Rng,
    detail: Detail,
    conifers: u32,
) -> crate::terrain::ChunkMesh {
    let (trunk_height, bark) = look.trunk.unwrap_or((look.height * 0.4, DEFAULT_BARK));
    let count = look.count.max(1);
    let colours = [look.material.colour, look.material.colour_alt];
    let needle = needles(colours);
    let mut trees = Vec::with_capacity(count as usize);
    for i in 0..count {
        let angle = (i as f32 + rng.range(-0.25, 0.25)) / count as f32 * TAU + rng.range(0.0, 1.0);
        let spread = rng.range(0.12, 0.3);
        let size = rng.range(0.8, 1.15);
        let tone_mix = rng.range(0.0, 0.6);
        let hue = rng.range(-1.0, 1.0);
        let lean = [rng.range(-1.0, 1.0), rng.range(-1.0, 1.0)].map(|l| l * MAX_LEAN);
        let pine = rng.unit() < PINE_SHARE;
        let seed = rng.next();
        let (x, z) = (angle.cos() * spread, angle.sin() * spread);
        // How far towards the open ground the tree stands, -1 (the forest's side) to 1.
        let open = (x / 0.3).clamp(-1.0, 1.0);
        let tree = if i >= conifers {
            // The crown climbs towards the canopy inside, a little higher on the forest's side;
            // on the open side a bough carries leaves down to the look's trunk height, lowest
            // nearest the open ground.
            let r = look.radius * size;
            let top = look.height * size * (1.0 + 0.08 * (-open).max(0.0));
            let base = top * (0.55 - 0.08 * open.max(0.0));
            let low = trunk_height * size * (1.0 - 0.25 * open.max(0.0));
            Tree {
                species: Species::Broadleaf,
                x,
                z,
                base,
                top,
                radius: r,
                half: (top - base) * 0.42,
                trunk: Some((
                    base + (top - base) * 0.3,
                    TRUNK_SHARE * look.height * size,
                    bark,
                )),
                tone: hued(mix3(colours[0], colours[1], tone_mix), hue),
                evergreen: false,
                tip: hued(colours[1], hue),
                lean,
                seed,
                role: Role::Edge,
                shift: r * (0.12 + 0.08 * open.max(0.0)),
                bough: low.min(base * 0.8),
            }
        } else if pine {
            let top = look.height * size * 1.12;
            let base = top * 0.56;
            Tree {
                species: Species::Pine,
                x,
                z,
                base,
                top,
                radius: look.radius * size * 1.05,
                half: 0.0,
                trunk: Some((
                    base + (top - base) * 0.5,
                    TRUNK_SHARE * look.height * size,
                    bark,
                )),
                tone: hued(mix3(needle[0], colours[0], 0.3), hue),
                evergreen: true,
                tip: hued(mix3(needle[1], colours[1], 0.2), hue),
                lean,
                seed,
                role: Role::Edge,
                shift: 0.0,
                bough: 0.0,
            }
        } else {
            let top = look.height * size * 1.06;
            let base = trunk_height * size * 0.3;
            Tree {
                species: Species::Spruce,
                x,
                z,
                base,
                top,
                radius: look.radius * size * 0.85,
                half: 0.0,
                trunk: Some((
                    base + (top - base) * 0.3,
                    0.9 * TRUNK_SHARE * look.height * size,
                    bark,
                )),
                tone: hued(mix3(needle[0], needle[1], tone_mix * 0.5), hue * 0.6),
                evergreen: true,
                tip: hued(needle[1], hue * 0.6),
                lean,
                seed,
                role: Role::Edge,
                shift: 0.0,
                bough: 0.0,
            }
        };
        trees.push(tree);
    }
    finish(&trees, detail)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::looks::{Generator, MaterialLook};

    /// The look of `generator` as the seed's rows `mesh.forest_edge` and `mesh.forest_centre`
    /// give it.
    fn look(generator: Generator) -> ObjectLook {
        let mut look = ObjectLook::new(
            generator,
            MaterialLook {
                program: Program::Foliage,
                colour: [0.18, 0.39, 0.16],
                colour_alt: [0.44, 0.59, 0.21],
                scale: 0.2,
            },
        );
        if generator == Generator::ForestCentre {
            look.count = 1;
            look.height = SEED_CENTRE_HEIGHT;
            look.radius = 0.85;
            look.trunk = Some((SEED_CENTRE_BARE, [0.36, 0.26, 0.19]));
        } else {
            look.height = 4.0;
            look.radius = 0.75;
            look.trunk = Some((0.6, [0.36, 0.26, 0.19]));
        }
        look
    }

    /// `mesh.forest_centre`'s height and bare trunk in the seed.
    const SEED_CENTRE_HEIGHT: f32 = 5.4;
    /// See [`SEED_CENTRE_HEIGHT`].
    const SEED_CENTRE_BARE: f32 = 3.6;

    /// Heights of the leaves of `mesh` and their x (towards the open ground on an edge tile).
    fn leaves(mesh: &crate::terrain::ChunkMesh) -> Vec<[f32; 2]> {
        mesh.positions
            .iter()
            .zip(&mesh.colors)
            .filter(|(_, c)| c[3] & 31 == Program::Foliage.id() as u8)
            .map(|(p, _)| [p[1], p[0]])
            .collect()
    }

    /// Task 231: inside a forest the leaves stand high on bare trunks, with only a low
    /// understorey under them, and reach the canopy's top; at its edge the crowns start low.
    #[test]
    fn inner_crowns_start_high_and_edge_crowns_low() {
        let (centre, edge) = (look(Generator::ForestCentre), look(Generator::ForestEdge));
        let bare = SEED_CENTRE_BARE;
        for detail in [Detail::Far, Detail::Near, Detail::Close] {
            for conifers in 0..=3 {
                for salt in 0..12 {
                    let inner = leaves(&forest_centre(
                        &centre,
                        &mut Rng::new(17, salt),
                        detail,
                        conifers,
                    ));
                    let case = format!("{detail:?} {conifers} {salt}");
                    let crowns: Vec<f32> = inner
                        .iter()
                        .map(|l| l[0])
                        .filter(|&y| y > UNDERSTOREY_TOP)
                        .collect();
                    let lowest = crowns.iter().copied().fold(f32::MAX, f32::min);
                    assert!(lowest >= 0.93 * bare, "{case}: {lowest}");
                    let highest = crowns.iter().copied().fold(f32::MIN, f32::max);
                    assert!(highest >= 0.9 * centre.height, "{case}: {highest}");
                    let outer = leaves(&forest_edge(
                        &edge,
                        &mut Rng::new(17, salt),
                        detail,
                        conifers,
                    ));
                    let low = outer.iter().map(|l| l[0]).fold(f32::MAX, f32::min);
                    assert!(low < 0.4 * bare && low < 0.5 * lowest, "{case}: {low}");
                }
            }
        }
    }

    /// An edge tree's crown is fuller and lower towards the open ground (+x): it stands out on
    /// that side and its low bough hangs there.
    #[test]
    fn edge_crowns_are_fuller_towards_the_open_ground() {
        let tree = Tree {
            species: Species::Broadleaf,
            x: 0.0,
            z: 0.0,
            base: 2.0,
            top: 4.6,
            radius: 0.5,
            half: 1.43,
            trunk: Some((2.8, 0.06, [0.36, 0.26, 0.19])),
            tone: [0.2, 0.4, 0.15],
            evergreen: false,
            tip: [0.4, 0.55, 0.2],
            lean: [0.0; 2],
            seed: 7,
            role: Role::Edge,
            shift: 0.07,
            bough: 0.6,
        };
        for detail in [Detail::Far, Detail::Near, Detail::Close] {
            let mut mesh = MeshBuilder::default();
            build_tree(&mut mesh, &tree, detail);
            let leaves = leaves(&mesh.finish());
            let open = leaves.iter().map(|l| l[1]).fold(f32::MIN, f32::max);
            let forest = -leaves.iter().map(|l| l[1]).fold(f32::MAX, f32::min);
            assert!(open > forest * 1.15, "{detail:?}: {open} {forest}");
            let low: Vec<&[f32; 2]> = leaves.iter().filter(|l| l[0] < tree.base * 0.6).collect();
            assert!(!low.is_empty(), "{detail:?}");
            assert!(low.iter().all(|l| l[1] > 0.0), "{detail:?}");
        }
    }

    #[test]
    fn conifer_share_rises_with_latitude_and_height() {
        // Near none in the lowlands at the equator, most beyond 50°, all near the poles.
        assert!(conifer_share(0.0, 0.0) < 0.01);
        assert!(conifer_share(10.0, 0.5) < 0.02);
        assert!(conifer_share(50.0, 0.0) > 0.75);
        assert!(conifer_share(75.0, 0.0) > 0.99);
        assert!(conifer_share(-75.0, 0.0) > 0.99, "either hemisphere");
        // High ground holds conifers at any latitude.
        assert!(conifer_share(0.0, RELIEF) > 0.99);
        assert!(conifer_share(0.0, 0.5 * RELIEF) > 0.3);
        // Rising, never falling, along both.
        for step in 0..90 {
            let (a, b) = (step as f32, step as f32 + 1.0);
            for height in [0.0, 1.0, 2.5, 4.0] {
                assert!(conifer_share(b, height) >= conifer_share(a, height));
            }
            let (low, high) = (
                step as f32 / 90.0 * RELIEF,
                (step + 1) as f32 / 90.0 * RELIEF,
            );
            for latitude in [0.0, 30.0, 45.0] {
                assert!(conifer_share(latitude, high) >= conifer_share(latitude, low));
            }
        }
    }

    #[test]
    fn conifer_choice_is_stable_for_a_seed_and_tile() {
        for tile in 0..200 {
            let first = conifers_on_tile(7, tile, 0.5, 3);
            assert_eq!(first, conifers_on_tile(7, tile, 0.5, 3));
            assert!(first <= 3);
            assert_eq!(conifers_on_tile(7, tile, 0.0, 3), 0);
            assert_eq!(conifers_on_tile(7, tile, 1.0, 3), 3);
        }
        // Mixed at half and half, and another seed draws another forest.
        let draws: Vec<u32> = (0..200).map(|t| conifers_on_tile(7, t, 0.5, 3)).collect();
        assert!((1..=2).all(|k| draws.contains(&k)));
        let other: Vec<u32> = (0..200).map(|t| conifers_on_tile(8, t, 0.5, 3)).collect();
        assert_ne!(draws, other);
        let mean = draws.iter().sum::<u32>() as f32 / 200.0;
        assert!((1.2..1.8).contains(&mean), "{mean}");
    }

    fn triangles(mesh: &crate::terrain::ChunkMesh) -> usize {
        mesh.indices.len() / 3
    }

    fn reach(mesh: &crate::terrain::ChunkMesh) -> ([f32; 3], [f32; 3]) {
        let mut low = [f32::MAX; 3];
        let mut high = [f32::MIN; 3];
        for p in &mesh.positions {
            for k in 0..3 {
                low[k] = low[k].min(p[k]);
                high[k] = high[k].max(p[k]);
            }
        }
        (low, high)
    }

    #[test]
    fn trees_grow_finer_up_close_and_keep_their_shape() {
        for generator in [Generator::ForestEdge, Generator::ForestCentre] {
            let look = look(generator);
            for conifers in 0..=3 {
                let build = |detail| {
                    let mut rng = Rng::new(11, 5);
                    match generator {
                        Generator::ForestEdge => forest_edge(&look, &mut rng, detail, conifers),
                        _ => forest_centre(&look, &mut rng, detail, conifers),
                    }
                };
                let (far, near, close) = (
                    build(Detail::Far),
                    build(Detail::Near),
                    build(Detail::Close),
                );
                assert!(
                    triangles(&far) < triangles(&near),
                    "{generator:?} {conifers}"
                );
                assert!(
                    triangles(&near) < triangles(&close),
                    "{generator:?} {conifers}"
                );
                assert!(close.positions.len() < usize::from(u16::MAX));
                // The close crowns fill about the same space as the near ones.
                let (near_low, near_high) = reach(&near);
                let (close_low, close_high) = reach(&close);
                for k in 0..3 {
                    let span = near_high[k] - near_low[k];
                    assert!(
                        (close_high[k] - near_high[k]).abs() < 0.25 * span,
                        "{generator:?} {conifers} {k}"
                    );
                    assert!(
                        (close_low[k] - near_low[k]).abs() < 0.25 * span,
                        "{generator:?} {conifers} {k}"
                    );
                }
                // Trunks show at every level, inside a forest too (task 231); up close they
                // have limbs.
                let bark = |m: &crate::terrain::ChunkMesh| {
                    m.colors
                        .iter()
                        .filter(|c| c[3] == Program::Bark.id() as u8)
                        .count()
                };
                assert!(
                    bark(&far) > 0 && bark(&close) > bark(&near),
                    "{generator:?} {conifers}"
                );
            }
        }
    }

    #[test]
    fn leaves_carry_their_trees_key_and_conifers_are_evergreen() {
        let look = look(Generator::ForestEdge);
        let leaves = |conifers: u32| {
            let mut rng = Rng::new(3, 9);
            let mesh = forest_edge(&look, &mut rng, Detail::Close, conifers);
            mesh.colors
                .iter()
                .filter(|c| c[3] & 31 == Program::Foliage.id() as u8)
                .map(|c| c[3])
                .collect::<Vec<u8>>()
        };
        let (broad, needle) = (leaves(0), leaves(3));
        assert!(!broad.is_empty() && !needle.is_empty());
        assert!(broad.iter().all(|a| a & EVERGREEN_BIT == 0));
        assert!(needle.iter().all(|a| a & EVERGREEN_BIT != 0));
        // The trees of a tile do not all share one key.
        let keys: std::collections::BTreeSet<u8> =
            broad.iter().map(|a| (a >> LEAF_KEY_SHIFT) & 3).collect();
        assert!(keys.len() > 1, "{keys:?}");
        // Bark keeps its plain program id.
        let mut rng = Rng::new(3, 9);
        let mesh = forest_edge(&look, &mut rng, Detail::Close, 0);
        assert!(mesh.colors.iter().any(|c| c[3] == Program::Bark.id() as u8));
    }

    #[test]
    fn conifers_are_darker_bluer_and_narrower() {
        let look = look(Generator::ForestEdge);
        let tile = |conifers: u32| {
            let mut rng = Rng::new(3, 9);
            forest_edge(&look, &mut rng, Detail::Near, conifers)
        };
        let foliage = |m: &crate::terrain::ChunkMesh| {
            let leaves: Vec<[f32; 3]> = m
                .colors
                .iter()
                .filter(|c| c[3] & 31 == Program::Foliage.id() as u8)
                .map(|c| [c[0], c[1], c[2]].map(f32::from))
                .collect();
            let n = leaves.len() as f32;
            leaves
                .iter()
                .fold([0.0; 3], |s, c| add(s, *c))
                .map(|v| v / n)
        };
        let (broad, needle) = (foliage(&tile(0)), foliage(&tile(3)));
        assert!(needle[1] < broad[1], "darker {needle:?} {broad:?}");
        assert!(
            needle[2] / needle[1] > broad[2] / broad[1],
            "bluer {needle:?} {broad:?}"
        );
        assert!(needle[0] / needle[1] < broad[0] / broad[1], "less yellow");
        // A spruce is far taller than it is wide.
        let spruce = Tree {
            species: Species::Spruce,
            x: 0.0,
            z: 0.0,
            base: 0.2,
            top: 1.5,
            radius: 0.27,
            half: 0.0,
            trunk: None,
            tone: [0.1, 0.3, 0.2],
            evergreen: true,
            tip: [0.15, 0.35, 0.22],
            lean: [0.0; 2],
            seed: 1,
            role: Role::Edge,
            shift: 0.0,
            bough: 0.0,
        };
        let mut mesh = MeshBuilder::default();
        build_tree(&mut mesh, &spruce, Detail::Near);
        let (low, high) = reach(&mesh.finish());
        assert!(high[1] - low[1] > 2.0 * (high[0] - low[0]));
    }
}
