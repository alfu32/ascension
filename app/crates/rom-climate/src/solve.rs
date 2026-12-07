// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The steady elliptic equations of the climate's bake (`app/docs/climate-model.md` §3):
//! `(B + iωC(x))·T − ∇·(D∇T) = S` on the unit sphere, for the annual mean (ω = 0) and the yearly
//! harmonic. Finite volumes on a latitude-longitude grid, solved by successive line
//! over-relaxation: each latitude circle is solved exactly (a cyclic tridiagonal system, which
//! takes the strong east-west coupling near the poles), the rows swept north to south. Pure
//! maths, `f64`, the same order of operations on every machine.

use std::f64::consts::PI;

/// A complex number, enough of one for the solver.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Complex {
    /// Real part.
    pub re: f64,
    /// Imaginary part.
    pub im: f64,
}

impl Complex {
    /// `re + i·im`.
    pub const fn new(re: f64, im: f64) -> Complex {
        Complex { re, im }
    }

    /// A real number.
    pub const fn real(re: f64) -> Complex {
        Complex { re, im: 0.0 }
    }

    /// The modulus.
    pub fn abs(self) -> f64 {
        self.re.hypot(self.im)
    }

    /// The argument, radians.
    pub fn arg(self) -> f64 {
        self.im.atan2(self.re)
    }

    /// `self · k`.
    pub fn scale(self, k: f64) -> Complex {
        Complex::new(self.re * k, self.im * k)
    }
}

impl std::ops::Add for Complex {
    type Output = Complex;
    fn add(self, o: Complex) -> Complex {
        Complex::new(self.re + o.re, self.im + o.im)
    }
}

impl std::ops::Sub for Complex {
    type Output = Complex;
    fn sub(self, o: Complex) -> Complex {
        Complex::new(self.re - o.re, self.im - o.im)
    }
}

impl std::ops::Mul for Complex {
    type Output = Complex;
    fn mul(self, o: Complex) -> Complex {
        Complex::new(
            self.re * o.re - self.im * o.im,
            self.re * o.im + self.im * o.re,
        )
    }
}

impl std::ops::Div for Complex {
    type Output = Complex;
    fn div(self, o: Complex) -> Complex {
        let d = o.re * o.re + o.im * o.im;
        Complex::new(
            (self.re * o.re + self.im * o.im) / d,
            (self.im * o.re - self.re * o.im) / d,
        )
    }
}

/// A latitude-longitude grid over the unit sphere: `width` columns of longitude from −180°,
/// `height` rows of latitude from the north pole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grid {
    /// Columns.
    pub width: usize,
    /// Rows.
    pub height: usize,
}

impl Grid {
    /// The latitude of the centre of row `j`, radians (north positive).
    pub fn lat(&self, j: usize) -> f64 {
        PI / 2.0 - (j as f64 + 0.5) * PI / self.height as f64
    }

    /// The longitude of the centre of column `i`, radians.
    pub fn lon(&self, i: usize) -> f64 {
        -PI + (i as f64 + 0.5) * 2.0 * PI / self.width as f64
    }

    /// Cells.
    pub fn len(&self) -> usize {
        self.width * self.height
    }

    /// Whether the grid has no cells.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// One equation `(B + iωC)·T − ∇·(D∇T) = S` on a grid.
#[derive(Clone, Copy, Debug)]
pub struct Problem<'a> {
    /// The grid.
    pub grid: Grid,
    /// The radiative damping `B`, W m⁻² K⁻¹.
    pub b: f64,
    /// The diffusion `D` on the unit sphere, W m⁻² K⁻¹.
    pub d: f64,
    /// The angular frequency of the harmonic, radians a year (0 for the annual mean).
    pub omega: f64,
    /// The heat capacity of each cell, W yr m⁻² K⁻¹.
    pub capacity: &'a [f64],
    /// The forcing of each cell, W m⁻².
    pub forcing: &'a [Complex],
    /// Heat carried east by the mean wind on each row, W m⁻² K⁻¹ per radian of arc (negative
    /// west; empty for none).
    pub advection: &'a [f64],
}

/// A solved field and how it was reached.
#[derive(Clone, Debug, PartialEq)]
pub struct Solution {
    /// The field, row by row from the north.
    pub field: Vec<Complex>,
    /// Sweeps of every row made.
    pub iterations: u32,
    /// The largest change of the last sweep, kelvin.
    pub last_change: f64,
    /// The largest residual of the equation over the cells at the end, W m⁻² (per unit area).
    pub residual: f64,
}

/// The over-relaxation of the line sweeps of a real problem (the annual mean): near the best
/// for the grids the bake uses (the smoothest north-south mode converges by about 0.8 a sweep
/// instead of 0.98 without it). The matrix is then symmetric positive definite, for which
/// over-relaxation below 2 always converges.
pub const RELAX: f64 = 1.75;
/// The relaxation of a harmonic's sweeps: plain line Gauss–Seidel. Its matrix is complex, and
/// over-relaxation diverged on mixed land and sea; Gauss–Seidel converges for any matrix whose
/// rows are diagonally dominant, as these are (|B + iωC| > 0).
pub const RELAX_HARMONIC: f64 = 1.0;

/// The conductances and areas of row `j`: (area, east-west, north, south).
fn row_geometry(grid: Grid, d: f64, j: usize) -> (f64, f64, f64, f64) {
    let dphi = PI / grid.height as f64;
    let dlam = 2.0 * PI / grid.width as f64;
    let north = PI / 2.0 - j as f64 * dphi;
    let south = north - dphi;
    // The poles' faces have no length.
    let cos_edge = |phi: f64| {
        if (phi.abs() - PI / 2.0).abs() < 1e-12 {
            0.0
        } else {
            phi.cos()
        }
    };
    let area = dlam * (north.sin() - south.sin());
    let east = d * dphi / (grid.lat(j).cos() * dlam);
    let n = d * cos_edge(north) * dlam / dphi;
    let s = d * cos_edge(south) * dlam / dphi;
    (area, east, n, s)
}

/// One latitude circle's cyclic tridiagonal system, factorised once: diagonal `diag[i]`, the
/// western neighbour's coefficient `−west` and the eastern's `−east` (the same along the row).
struct Row {
    /// The sub-diagonal: the western neighbour (the eastern is folded into `upper`).
    sub: Complex,
    /// The modified super-diagonal of the factorisation.
    upper: Vec<Complex>,
    /// The pivots.
    pivot: Vec<Complex>,
    /// The solution for the correction vector of the cyclic system (Sherman–Morrison).
    z: Vec<Complex>,
    /// `γ`, and the denominator of the correction.
    gamma: Complex,
    denominator: Complex,
}

impl Row {
    fn new(diag: &[Complex], west: f64, east: f64) -> Row {
        let n = diag.len();
        let (sub, sup) = (Complex::real(-west), Complex::real(-east));
        // The corners: the last cell's eastern neighbour is the first (alpha), the first's
        // western neighbour the last (beta).
        let (alpha, beta) = (sup, sub);
        let gamma = Complex::real(0.0) - diag[0];
        let mut b: Vec<Complex> = diag.to_vec();
        b[0] = b[0] - gamma;
        b[n - 1] = b[n - 1] - alpha * beta / gamma;
        let mut upper = vec![Complex::default(); n];
        let mut pivot = vec![Complex::default(); n];
        pivot[0] = b[0];
        upper[0] = sup / pivot[0];
        for i in 1..n {
            pivot[i] = b[i] - sub * upper[i - 1];
            upper[i] = sup / pivot[i];
        }
        let mut row = Row {
            sub,
            upper,
            pivot,
            z: Vec::new(),
            gamma,
            denominator: Complex::default(),
        };
        let mut u = vec![Complex::default(); n];
        u[0] = gamma;
        u[n - 1] = alpha;
        let z = row.tridiagonal(&u);
        row.denominator = Complex::real(1.0) + z[0] + beta * z[n - 1] / gamma;
        row.z = z;
        row
    }

    /// Solves the tridiagonal part (without the corners) for `rhs`.
    fn tridiagonal(&self, rhs: &[Complex]) -> Vec<Complex> {
        let n = rhs.len();
        let mut x = vec![Complex::default(); n];
        x[0] = rhs[0] / self.pivot[0];
        for i in 1..n {
            x[i] = (rhs[i] - self.sub * x[i - 1]) / self.pivot[i];
        }
        for i in (0..n - 1).rev() {
            x[i] = x[i] - self.upper[i] * x[i + 1];
        }
        x
    }

    /// Solves the cyclic system for `rhs`.
    fn solve(&self, rhs: &[Complex]) -> Vec<Complex> {
        let n = rhs.len();
        let mut x = self.tridiagonal(rhs);
        let beta = self.sub;
        let fact = (x[0] + beta * x[n - 1] / self.gamma) / self.denominator;
        for (xi, zi) in x.iter_mut().zip(&self.z) {
            *xi = *xi - fact * *zi;
        }
        x
    }
}

/// The coefficients of row `j` with the zonal advection: (area, west, east, north, south,
/// diagonal's transport part). Upwind: the wind's own side weighs more, so the rows stay
/// diagonally dominant.
fn row_coefficients(problem: &Problem<'_>, j: usize) -> [f64; 6] {
    let grid = problem.grid;
    let (area, e, n, s) = row_geometry(grid, problem.d, j);
    let dlam = 2.0 * PI / grid.width as f64;
    let v = problem.advection.get(j).copied().unwrap_or(0.0);
    let adv = v.abs() * area / (grid.lat(j).cos() * dlam);
    let (west, east) = if v >= 0.0 { (e + adv, e) } else { (e, e + adv) };
    [area, west, east, n, s, 2.0 * e + adv + n + s]
}

/// Solves `problem` from a zero field until no cell changes by more than `tolerance` kelvin in
/// a sweep, or `max_sweeps` sweeps. Should the over-relaxation of a real problem not converge
/// (it is proven only without advection), it starts again without it.
pub fn solve(problem: &Problem<'_>, tolerance: f64, max_sweeps: u32) -> Solution {
    let relax = if problem.omega == 0.0 {
        RELAX
    } else {
        RELAX_HARMONIC
    };
    let first = sweep(problem, tolerance, max_sweeps, relax);
    if first.last_change <= tolerance || relax == 1.0 {
        return first;
    }
    let mut again = sweep(problem, tolerance, max_sweeps, 1.0);
    again.iterations += first.iterations;
    again
}

fn sweep(problem: &Problem<'_>, tolerance: f64, max_sweeps: u32, relax: f64) -> Solution {
    let grid = problem.grid;
    let (w, h) = (grid.width, grid.height);
    assert_eq!(problem.capacity.len(), grid.len());
    assert_eq!(problem.forcing.len(), grid.len());
    let coefficients: Vec<[f64; 6]> = (0..h).map(|j| row_coefficients(problem, j)).collect();
    let rows: Vec<Row> = (0..h)
        .map(|j| {
            let [area, west, east, _, _, transport] = coefficients[j];
            let diag: Vec<Complex> = (0..w)
                .map(|i| {
                    let k = Complex::new(problem.b, problem.omega * problem.capacity[j * w + i]);
                    k.scale(area) + Complex::real(transport)
                })
                .collect();
            Row::new(&diag, west, east)
        })
        .collect();
    let mut field = vec![Complex::default(); grid.len()];
    let mut rhs = vec![Complex::default(); w];
    let mut iterations = 0;
    let mut last_change = f64::INFINITY;
    while iterations < max_sweeps && last_change > tolerance {
        last_change = 0.0;
        for j in 0..h {
            let [area, _, _, n, s, _] = coefficients[j];
            for (i, r) in rhs.iter_mut().enumerate() {
                let mut v = problem.forcing[j * w + i].scale(area);
                if j > 0 {
                    v = v + field[(j - 1) * w + i].scale(n);
                }
                if j + 1 < h {
                    v = v + field[(j + 1) * w + i].scale(s);
                }
                *r = v;
            }
            let new = rows[j].solve(&rhs);
            for (i, value) in new.iter().enumerate() {
                let old = field[j * w + i];
                let next = old + (*value - old).scale(relax);
                last_change = last_change.max((next - old).abs());
                field[j * w + i] = next;
            }
        }
        iterations += 1;
        if !last_change.is_finite() {
            break;
        }
    }
    let residual = residual(problem, &coefficients, &field);
    Solution {
        field,
        iterations,
        last_change,
        residual,
    }
}

/// The largest residual of the discrete equation per unit area, W m⁻².
fn residual(problem: &Problem<'_>, coefficients: &[[f64; 6]], field: &[Complex]) -> f64 {
    let Grid {
        width: w,
        height: h,
    } = problem.grid;
    let mut worst: f64 = 0.0;
    for (j, [area, west, east, n, s, transport]) in coefficients.iter().copied().enumerate() {
        for i in 0..w {
            let at = |ii: usize, jj: usize| field[jj * w + ii];
            let k = Complex::new(problem.b, problem.omega * problem.capacity[j * w + i]);
            let mut lhs = (k.scale(area) + Complex::real(transport)) * at(i, j)
                - at((i + w - 1) % w, j).scale(west)
                - at((i + 1) % w, j).scale(east);
            if j > 0 {
                lhs = lhs - at(i, j - 1).scale(n);
            }
            if j + 1 < h {
                lhs = lhs - at(i, j + 1).scale(s);
            }
            let r = (lhs - problem.forcing[j * w + i].scale(area)).scale(1.0 / area);
            worst = worst.max(r.abs());
        }
    }
    worst
}

/// The Legendre polynomial `P_n(x)` for `n` up to 4.
pub fn legendre(n: u32, x: f64) -> f64 {
    match n {
        0 => 1.0,
        1 => x,
        2 => 0.5 * (3.0 * x * x - 1.0),
        3 => 0.5 * (5.0 * x * x * x - 3.0 * x),
        4 => (35.0 * x.powi(4) - 30.0 * x * x + 3.0) / 8.0,
        _ => unimplemented!("P_{n}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn complex_arithmetic() {
        let a = Complex::new(1.0, 2.0);
        let b = Complex::new(-3.0, 0.5);
        let q = a / b;
        let back = q * b;
        assert!((back.re - a.re).abs() < 1e-12 && (back.im - a.im).abs() < 1e-12);
        assert!((Complex::new(0.0, 1.0).arg() - PI / 2.0).abs() < 1e-12);
    }

    #[test]
    fn a_cyclic_row_is_solved_exactly() {
        let diag: Vec<Complex> = (0..9)
            .map(|i| Complex::new(3.0 + 0.1 * i as f64, 0.4 * i as f64))
            .collect();
        let e = 1.2;
        let row = Row::new(&diag, e, 0.7 * e);
        let rhs: Vec<Complex> = (0..9).map(|i| Complex::new(i as f64, 1.0)).collect();
        let x = row.solve(&rhs);
        for i in 0..9 {
            let left = diag[i] * x[i] - x[(i + 1) % 9].scale(0.7 * e) - x[(i + 8) % 9].scale(e);
            assert!((left - rhs[i]).abs() < 1e-10, "row {i}");
        }
    }

    /// On a uniform sphere the Legendre polynomials are the operator's eigenfunctions:
    /// `∇²P_n = −n(n+1)P_n`, so `T = S_n P_n / (B + iωC + n(n+1)D)` (North et al. 1981).
    #[test]
    fn a_uniform_sphere_gives_the_closed_form() {
        let grid = Grid {
            width: 64,
            height: 48,
        };
        let (b, d) = (2.09, 0.649);
        for (n, omega, c) in [
            (0, 0.0, 0.0),
            (2, 0.0, 0.0),
            (1, 2.0 * PI, 0.334),
            (1, 2.0 * PI, 9.82),
        ] {
            let capacity = vec![c; grid.len()];
            let forcing: Vec<Complex> = (0..grid.len())
                .map(|k| Complex::real(100.0 * legendre(n, grid.lat(k / grid.width).sin())))
                .collect();
            let problem = Problem {
                grid,
                b,
                d,
                omega,
                capacity: &capacity,
                forcing: &forcing,
                advection: &[1.5; 48],
            };
            let solution = solve(&problem, 1e-7, 2000);
            assert!(
                solution.iterations < 1500,
                "{n}: {} sweeps",
                solution.iterations
            );
            assert!(
                solution.residual < 1e-3,
                "{n}: residual {}",
                solution.residual
            );
            let gain = Complex::real(100.0) / Complex::new(b + (n * (n + 1)) as f64 * d, omega * c);
            for j in 0..grid.height {
                let want = gain.scale(legendre(n, grid.lat(j).sin()));
                for i in [0, 17, 63] {
                    let got = solution.field[j * grid.width + i];
                    let err = (got - want).abs();
                    assert!(
                        err < 0.01 * gain.abs() + 1e-6,
                        "P{n} row {j}: {got:?} vs {want:?}"
                    );
                }
            }
        }
    }
}
