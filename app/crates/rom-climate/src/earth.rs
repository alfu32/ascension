// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! An Earth-like test planet: rough outlines of the continents and their main mountains
//! on a latitude-longitude grid, to check that the climate puts dry belts, rain belts and snow
//! lines where Earth has them. Coarse on purpose (a few dozen points a continent); only the
//! layout of land and sea and the big ranges matter to the climate.

use super::Geography;
use crate::noise::smoothstep;

/// Outlines, (longitude, latitude) in degrees.
const NORTH_AMERICA: &[(f32, f32)] = &[
    (-166.0, 68.0),
    (-156.0, 71.0),
    (-125.0, 70.0),
    (-95.0, 72.0),
    (-80.0, 64.0),
    (-62.0, 58.0),
    (-56.0, 50.0),
    (-67.0, 44.0),
    (-76.0, 35.0),
    (-80.0, 25.0),
    (-90.0, 30.0),
    (-97.0, 26.0),
    (-87.0, 21.0),
    (-83.0, 10.0),
    (-78.0, 8.0),
    (-85.0, 13.0),
    (-105.0, 20.0),
    (-117.0, 32.0),
    (-124.0, 40.0),
    (-124.0, 48.0),
    (-135.0, 58.0),
    (-152.0, 58.0),
    (-165.0, 55.0),
    (-166.0, 62.0),
];
const SOUTH_AMERICA: &[(f32, f32)] = &[
    (-78.0, 8.0),
    (-60.0, 10.0),
    (-50.0, 0.0),
    (-35.0, -6.0),
    (-40.0, -22.0),
    (-48.0, -28.0),
    (-58.0, -38.0),
    (-65.0, -42.0),
    (-68.0, -55.0),
    (-74.0, -50.0),
    (-73.0, -40.0),
    (-71.0, -30.0),
    (-70.0, -18.0),
    (-76.0, -14.0),
    (-81.0, -5.0),
    (-80.0, 1.0),
    (-77.0, 7.0),
];
const AFRICA: &[(f32, f32)] = &[
    (-17.0, 21.0),
    (-10.0, 30.0),
    (-6.0, 36.0),
    (10.0, 37.0),
    (20.0, 32.0),
    (32.0, 31.0),
    (35.0, 28.0),
    (43.0, 12.0),
    (51.0, 12.0),
    (40.0, -5.0),
    (40.0, -15.0),
    (35.0, -24.0),
    (33.0, -29.0),
    (20.0, -35.0),
    (18.0, -32.0),
    (12.0, -18.0),
    (13.0, -6.0),
    (9.0, 4.0),
    (-8.0, 4.0),
    (-16.0, 12.0),
];
const EURASIA: &[(f32, f32)] = &[
    (-10.0, 36.0),
    (-9.0, 44.0),
    (-4.0, 48.0),
    (5.0, 53.0),
    (8.0, 57.0),
    (5.0, 62.0),
    (15.0, 69.0),
    (30.0, 71.0),
    (60.0, 70.0),
    (80.0, 73.0),
    (110.0, 77.0),
    (140.0, 72.0),
    (179.5, 68.0),
    (179.5, 62.0),
    (160.0, 60.0),
    (142.0, 50.0),
    (140.0, 40.0),
    (130.0, 34.0),
    (121.0, 31.0),
    (122.0, 25.0),
    (110.0, 20.0),
    (105.0, 9.0),
    (100.0, 10.0),
    (98.0, 16.0),
    (94.0, 17.0),
    (92.0, 22.0),
    (87.0, 21.0),
    (80.0, 15.0),
    (77.0, 8.0),
    (73.0, 17.0),
    (72.0, 21.0),
    (67.0, 24.0),
    (58.0, 22.0),
    (55.0, 17.0),
    (44.0, 12.0),
    (43.0, 15.0),
    (35.0, 28.0),
    (34.0, 32.0),
    (36.0, 36.0),
    (27.0, 37.0),
    (23.0, 36.0),
    (20.0, 40.0),
    (13.0, 45.0),
    (12.0, 44.0),
    (16.0, 40.0),
    (8.0, 44.0),
    (3.0, 43.0),
    (-1.0, 37.0),
    (-6.0, 36.0),
];
const AUSTRALIA: &[(f32, f32)] = &[
    (114.0, -22.0),
    (122.0, -17.0),
    (130.0, -12.0),
    (137.0, -12.0),
    (142.0, -11.0),
    (146.0, -19.0),
    (153.0, -26.0),
    (150.0, -37.0),
    (141.0, -38.0),
    (135.0, -35.0),
    (129.0, -32.0),
    (115.0, -34.0),
];
const GREENLAND: &[(f32, f32)] = &[
    (-55.0, 60.0),
    (-42.0, 60.0),
    (-20.0, 70.0),
    (-18.0, 80.0),
    (-40.0, 83.0),
    (-60.0, 80.0),
    (-70.0, 77.0),
    (-55.0, 70.0),
];

/// A mountain range: a line of (longitude, latitude), a half-width in degrees and a height in
/// tiles (one tile 800 m).
type Range = (&'static [(f32, f32)], f32, f32);

/// The ranges that shape the climate.
const RANGES: &[Range] = &[
    // The western cordillera of North America.
    (
        &[
            (-150.0, 62.0),
            (-123.0, 50.0),
            (-110.0, 40.0),
            (-107.0, 32.0),
            (-104.0, 20.0),
        ],
        5.0,
        2.8,
    ),
    // The Andes.
    (
        &[
            (-78.0, 8.0),
            (-79.0, -5.0),
            (-70.0, -18.0),
            (-70.0, -33.0),
            (-72.0, -50.0),
        ],
        2.5,
        4.6,
    ),
    // The Himalaya and the Tibetan plateau.
    (&[(75.0, 35.0), (88.0, 32.0), (100.0, 33.0)], 6.0, 5.0),
    // The Alps.
    (&[(6.0, 45.0), (14.0, 47.0)], 2.0, 2.2),
    // The Ethiopian and East African highlands.
    (&[(39.0, 10.0), (37.0, 0.0), (35.0, -8.0)], 4.0, 2.2),
    // The Appalachians and the Urals.
    (&[(-85.0, 34.0), (-72.0, 44.0)], 3.0, 0.9),
    (&[(60.0, 50.0), (60.0, 67.0)], 2.5, 0.8),
];

/// Whether (`lon`, `lat`) is inside the outline (even-odd rule).
fn inside(outline: &[(f32, f32)], lon: f32, lat: f32) -> bool {
    let mut inside = false;
    let n = outline.len();
    for k in 0..n {
        let (x1, y1) = outline[k];
        let (x2, y2) = outline[(k + 1) % n];
        if (y1 > lat) != (y2 > lat) {
            let x = x1 + (lat - y1) / (y2 - y1) * (x2 - x1);
            if lon < x {
                inside = !inside;
            }
        }
    }
    inside
}

/// Distance in degrees of arc (roughly) from (`lon`, `lat`) to a range's line.
fn to_line(line: &[(f32, f32)], lon: f32, lat: f32) -> f32 {
    let k = lat.to_radians().cos().max(0.1);
    let p = (lon * k, lat);
    let mut best = f32::INFINITY;
    for pair in line.windows(2) {
        let a = (pair[0].0 * k, pair[0].1);
        let b = (pair[1].0 * k, pair[1].1);
        let ab = (b.0 - a.0, b.1 - a.1);
        let t = (((p.0 - a.0) * ab.0 + (p.1 - a.1) * ab.1) / (ab.0 * ab.0 + ab.1 * ab.1))
            .clamp(0.0, 1.0);
        let q = (a.0 + t * ab.0, a.1 + t * ab.1);
        best = best.min((p.0 - q.0).hypot(p.1 - q.1));
    }
    best
}

/// Land at (`lon`, `lat`), degrees.
pub fn is_land(lon: f32, lat: f32) -> bool {
    lat < -68.0
        || [
            NORTH_AMERICA,
            SOUTH_AMERICA,
            AFRICA,
            EURASIA,
            AUSTRALIA,
            GREENLAND,
        ]
        .iter()
        .any(|outline| inside(outline, lon, lat))
}

/// Height of the land at (`lon`, `lat`), tiles: low plains, the ranges, and the ice sheets of
/// Antarctica and Greenland.
pub fn height(lon: f32, lat: f32) -> f32 {
    let mut h: f32 = 0.25;
    for (line, width, top) in RANGES {
        let d = to_line(line, lon, lat) / width;
        h = h.max(top * (-d * d).exp());
    }
    h = h.max(3.5 * smoothstep(-68.0, -80.0, lat));
    if inside(GREENLAND, lon, lat) {
        h = h.max(2.5);
    }
    h
}

/// The Earth-like test planet on a `width` by `height` grid, of `radius` tiles.
pub fn earth_like(width: usize, height_rows: usize, radius: f32) -> Geography {
    let mut geo = Geography::uniform(width, height_rows, 0.0, radius);
    for j in 0..height_rows {
        let lat = 90.0 - (j as f32 + 0.5) * 180.0 / height_rows as f32;
        for i in 0..width {
            let lon = -180.0 + (i as f32 + 0.5) * 360.0 / width as f32;
            if is_land(lon, lat) {
                let k = j * width + i;
                geo.land[k] = 1.0;
                geo.elevation[k] = height(lon, lat);
            }
        }
    }
    geo
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_continents_are_where_earths_are() {
        for (lon, lat) in [
            (15.0, 22.0),
            (90.0, 50.0),
            (-100.0, 40.0),
            (-60.0, -10.0),
            (135.0, -25.0),
            (0.0, -80.0),
            (2.0, 48.0),
        ] {
            assert!(is_land(lon, lat), "land at {lon} {lat}");
        }
        for (lon, lat) in [(-30.0, 30.0), (-150.0, 0.0), (70.0, -20.0), (-40.0, -50.0)] {
            assert!(!is_land(lon, lat), "sea at {lon} {lat}");
        }
        assert!(height(-70.0, -20.0) > 4.0, "the Andes");
        assert!(height(88.0, 32.0) > 4.5, "Tibet");
        assert!(height(-100.0, 40.0) < 1.0, "the plains");
        let geo = earth_like(128, 64, 100.0);
        let land = geo.land.iter().sum::<f32>() / geo.land.len() as f32;
        assert!((0.2..0.45).contains(&land), "land share {land}");
    }
}
