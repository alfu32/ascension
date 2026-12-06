// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The small pure pieces the climate's weather needs (`app/docs/climate-model.md` §5): a smooth
//! step, an integer hash, value noise, and the warped, zonally stretched pattern the weather
//! noise is ranked from. Integer mixing for the hash, so a seed gives the same numbers on every
//! machine.

use std::f32::consts::{PI, TAU};

/// Smooth Hermite step from `lo` to `hi` (GLSL's `smoothstep`).
pub fn smoothstep(lo: f32, hi: f32, x: f32) -> f32 {
    let t = ((x - lo) / (hi - lo)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A number in [0, 1) for the lattice cell `c` and `seed`, by integer mixing only.
pub fn hash(seed: u32, c: [i32; 3]) -> f32 {
    let mut h = seed;
    h ^= (c[0] as u32).wrapping_mul(0x8DA6_B343);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h ^= (c[1] as u32).wrapping_mul(0xD816_3841);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    h ^= (c[2] as u32).wrapping_mul(0xCB1A_B31F);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 16;
    (h >> 8) as f32 / 16_777_216.0
}

/// Value noise in [0, 1] at `p`: trilinear between hashed lattice values, smoothed.
pub fn value_noise(seed: u32, p: [f32; 3]) -> f32 {
    let i = p.map(f32::floor);
    let u = [0, 1, 2].map(|k| {
        let t = p[k] - i[k];
        t * t * (3.0 - 2.0 * t)
    });
    let c = i.map(|v| v as i32);
    let h = |dx: i32, dy: i32, dz: i32| hash(seed, [c[0] + dx, c[1] + dy, c[2] + dz]);
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let x00 = lerp(h(0, 0, 0), h(1, 0, 0), u[0]);
    let x10 = lerp(h(0, 1, 0), h(1, 1, 0), u[0]);
    let x01 = lerp(h(0, 0, 1), h(1, 0, 1), u[0]);
    let x11 = lerp(h(0, 1, 1), h(1, 1, 1), u[0]);
    lerp(lerp(x00, x10, u[1]), lerp(x01, x11, u[1]), u[2])
}

/// Lattice cells of the pattern's first octave across the planet's radius.
const BASE: f32 = 2.2;
/// How much the pattern is squeezed north to south, so weather is longer east to west.
const ZONAL: f32 = 1.8;
/// How far the warp moves the pattern, lattice cells.
const WARP: f32 = 0.8;
/// Octaves of the pattern.
const OCTAVES: u32 = 5;

/// The weather pattern in [0, 1] at the unit direction `d` for `seed`: a few octaves of value
/// noise, warped by a coarser noise and stretched along the latitudes.
pub fn pattern(seed: u32, d: [f32; 3]) -> f32 {
    let p = [d[0] * BASE, d[1] * BASE * ZONAL, d[2] * BASE];
    let low = p.map(|c| c * 0.6);
    let warp = [0x51ED_27A3_u32, 0x2C9E_5F11, 0x7A4B_C2D5]
        .map(|salt| 2.0 * value_noise(seed ^ salt, low) - 1.0);
    let mut q: [f32; 3] = std::array::from_fn(|k| p[k] + WARP * warp[k]);
    let (mut sum, mut amp, mut total) = (0.0, 1.0, 0.0);
    for octave in 0..OCTAVES {
        sum += amp * value_noise(seed.wrapping_add(octave.wrapping_mul(0x9E37_79B9)), q);
        total += amp;
        amp *= 0.5;
        q = [q[0] * 2.03 + 7.1, q[1] * 2.03 + 3.7, q[2] * 2.03 + 5.3];
    }
    sum / total
}

/// The seed of a body's weather pattern, from the match's seed and the body's universe id.
pub fn body_seed(match_seed: u32, body: u32) -> u32 {
    let mut h = match_seed ^ body.wrapping_mul(0x9E37_79B9) ^ 0xC10D_5EED;
    h = (h ^ (h >> 16)).wrapping_mul(0x7FEB_352D);
    h = (h ^ (h >> 15)).wrapping_mul(0x846C_A68B);
    h ^ (h >> 16)
}

/// The unit direction through the centre of texel (`i`, `j`) of a latitude-longitude grid
/// `width` by `height` (rows from the north pole, columns from −180°), +y north.
pub fn texel_dir(i: usize, j: usize, width: usize, height: usize) -> [f32; 3] {
    let lon = ((i as f32 + 0.5) / width as f32 - 0.5) * TAU;
    let colat = (j as f32 + 0.5) / height as f32 * PI;
    [
        colat.sin() * lon.cos(),
        colat.cos(),
        colat.sin() * lon.sin(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_noise_stays_in_range_and_repeats() {
        for k in 0..500 {
            let p = [k as f32 * 0.37 - 40.0, k as f32 * 0.11, -(k as f32) * 0.23];
            let v = value_noise(9, p);
            assert!((0.0..=1.0).contains(&v));
            assert_eq!(v, value_noise(9, p));
            let d = texel_dir(k % 64, k % 32, 64, 32);
            let w = pattern(3, d);
            assert!((0.0..=1.0).contains(&w));
        }
        assert_ne!(body_seed(1, 2), body_seed(1, 3));
        assert_ne!(body_seed(1, 2), body_seed(2, 2));
        let north = texel_dir(0, 0, 64, 32);
        assert!(north[1] > 0.99);
    }
}
