// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Integer geometry of the star map (task 59): distances between systems and the rule a route
//! between two systems follows. The map generator joins its systems by it before play, and the
//! simulation joins a star an ascended player creates by it during the match (task 233).

/// A point of the star map in map units: the equatorial frame, the Sun at the origin.
pub type MapPoint = [i64; 3];

/// A route passes at least this far (map units) from every other system.
pub const ROUTE_CLEARANCE: i64 = 40;

/// Squared distance between two points of the star map.
pub fn dist2(a: MapPoint, b: MapPoint) -> i64 {
    (a[0] - b[0]).pow(2) + (a[1] - b[1]).pow(2) + (a[2] - b[2]).pow(2)
}

/// Squared distance from `c` to the segment `ab`.
pub fn segment_dist2(a: MapPoint, b: MapPoint, c: MapPoint) -> i64 {
    let len2 = dist2(a, b);
    let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let ac = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    let t = ab[0] * ac[0] + ab[1] * ac[1] + ab[2] * ac[2];
    if len2 == 0 || t <= 0 {
        dist2(a, c)
    } else if t >= len2 {
        dist2(b, c)
    } else {
        let x = [
            i128::from(ab[1]) * i128::from(ac[2]) - i128::from(ab[2]) * i128::from(ac[1]),
            i128::from(ab[2]) * i128::from(ac[0]) - i128::from(ab[0]) * i128::from(ac[2]),
            i128::from(ab[0]) * i128::from(ac[1]) - i128::from(ab[1]) * i128::from(ac[0]),
        ];
        ((x[0] * x[0] + x[1] * x[1] + x[2] * x[2]) / i128::from(len2)) as i64
    }
}

/// The route rule: may a route join the systems at `a` and `b`, the other systems standing at
/// `others`? It passes at least `clearance` from each of them and, when `lune` holds, none lies
/// nearer to both ends than they are to each other (the relative neighbourhood rule: only real
/// neighbours are joined).
pub fn route_clear(
    a: MapPoint,
    b: MapPoint,
    mut others: impl Iterator<Item = MapPoint>,
    clearance: i64,
    lune: bool,
) -> bool {
    let ab = dist2(a, b);
    others.all(|p| {
        // The cheap neighbourhood test first: on a large map it refuses most candidates.
        !(lune && dist2(a, p).max(dist2(b, p)) < ab)
            && segment_dist2(a, b, p) >= clearance * clearance
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distance_to_a_segment_and_the_route_rule() {
        let (a, b) = ([0, 0, 0], [100, 0, 0]);
        assert_eq!(segment_dist2(a, b, [50, 30, 0]), 900);
        assert_eq!(segment_dist2(a, b, [-30, 40, 0]), 2500);
        assert_eq!(segment_dist2(a, b, [130, 0, 40]), 2500);
        // A system beside the middle of the route blocks it; one far off does not.
        assert!(!route_clear(a, b, [[50, 30, 0]].into_iter(), 40, false));
        assert!(route_clear(a, b, [[50, 60, 0]].into_iter(), 40, false));
        // Within the lune of the pair (nearer both ends than they are to each other).
        assert!(!route_clear(a, b, [[50, 60, 0]].into_iter(), 40, true));
        assert!(route_clear(a, b, [[50, 0, 90]].into_iter(), 40, true));
    }
}
