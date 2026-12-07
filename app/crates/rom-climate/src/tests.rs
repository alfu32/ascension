// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The climate's checks: the closed form on a uniform planet, periodicity, the same bake
//! for the same seed and terrain, and Earth's belts and snow lines on the Earth-like planet.

use std::sync::OnceLock;

use super::earth::earth_like;
use super::solve::legendre;
use super::*;

/// The Earth-like planet, baked once for every test (256 × 128, solved on 64 × 32).
fn earth() -> &'static Baked {
    static EARTH: OnceLock<Baked> = OnceLock::new();
    EARTH.get_or_init(|| bake(&earth_like(256, 128, 100.0), 1, 3))
}

fn dir(lon: f32, lat: f32) -> [f32; 3] {
    let (lat, lon) = (lat.to_radians(), lon.to_radians());
    [lat.cos() * lon.cos(), lat.sin(), lat.cos() * lon.sin()]
}

fn texel(b: &Baked, lon: f32, lat: f32) -> usize {
    let i = (((lon + 180.0) / 360.0 * b.width as f32) as usize).min(b.width - 1);
    let j = (((90.0 - lat) / 180.0 * b.height as f32) as usize).min(b.height - 1);
    j * b.width + i
}

/// The Legendre coefficients `f_n`, n = 0..=4, of `f(sin φ)` (Gauss–Legendre would do; a fine
/// midpoint rule in x = sin φ is enough here).
fn project(f: impl Fn(f64) -> Complex) -> [Complex; 5] {
    const N: usize = 4000;
    let mut out = [Complex::default(); 5];
    for m in 0..N {
        let x = -1.0 + (m as f64 + 0.5) * 2.0 / N as f64;
        let v = f(x);
        for (n, slot) in out.iter_mut().enumerate() {
            let weight = (2 * n + 1) as f64 / 2.0 * legendre(n as u32, x) * 2.0 / N as f64;
            *slot = *slot + v.scale(weight);
        }
    }
    out
}

/// On a uniform planet the solve is the closed form of North, Cahalan & Coakley (1981):
/// `T = Σ f_n P_n(sin φ) / (B + n(n+1)D + iωC)` — for the annual mean
/// `T0 + T2·P2(sin φ) + …`, and for the yearly harmonic `A(C)·sin φ·cos(2πτ − λ(C)) + …` with
/// `A = S1/√((B + 2D)² + (ωC)²)`, `λ = atan(ωC/(B + 2D))`.
#[test]
fn the_solve_is_the_closed_form_on_a_uniform_planet() {
    for (land, capacity) in [(0.0, CAPACITY_SEA), (1.0, CAPACITY_LAND)] {
        let geo = Geography::uniform(256, 128, land, 100.0);
        let b = bake(&geo, 1, 1);
        for k in 0..2 {
            let coeffs = project(|x| {
                let lat = x.asin();
                let s = insolation_harmonics(lat)[k].scale(SOLAR * coalbedo(lat));
                if k == 0 { s - Complex::real(OLR_A) } else { s }
            });
            let omega = std::f64::consts::TAU * k as f64;
            // The polar seas are under ice (a smaller heat capacity, §3.2): the uniform planet's
            // closed form holds away from them.
            let lats: &[f32] = if k == 0 {
                &[-75.0, -45.0, -10.0, 0.0, 20.0, 45.0, 70.0]
            } else {
                &[-45.0, -10.0, 0.0, 20.0, 45.0]
            };
            for &lat in lats {
                let x = f64::from(lat.to_radians().sin());
                let want = (0..5).fold(Complex::default(), |sum, n| {
                    let gain = Complex::real(1.0)
                        / Complex::new(OLR_B + (n * (n + 1)) as f64 * DIFFUSION, omega * capacity);
                    sum + coeffs[n] * gain.scale(legendre(n as u32, x))
                });
                let t = texel(&b, 30.0, lat);
                let got = if k == 0 {
                    Complex::real(f64::from(b.mean[t]))
                } else {
                    Complex::new(f64::from(b.cycle[t][0]), f64::from(b.cycle[t][1]))
                };
                assert!(
                    (got - want).abs() < 0.6,
                    "land {land}, harmonic {k}, {lat}°: solved {got:?}, closed form {want:?}"
                );
            }
        }
        // The card's form at 45° N: amplitude and lag of the yearly cycle.
        let t = texel(&b, 30.0, 45.0);
        let c = Complex::new(f64::from(b.cycle[t][0]), f64::from(b.cycle[t][1]));
        let s1 =
            project(|x| insolation_harmonics(x.asin())[1].scale(SOLAR * coalbedo(x.asin())))[1];
        let bp = OLR_B + 2.0 * DIFFUSION;
        let amp = s1.abs() * (std::f64::consts::FRAC_1_SQRT_2)
            / bp.hypot(std::f64::consts::TAU * capacity);
        let lag = (std::f64::consts::TAU * capacity / bp).atan();
        println!(
            "uniform land {land}: 45°N amplitude {:.2} K (P1 alone {:.2} K), lag {:.1} days (P1 alone {:.1})",
            c.abs(),
            amp,
            (-std::f64::consts::FRAC_PI_2 - c.arg()).rem_euclid(std::f64::consts::TAU)
                / std::f64::consts::TAU
                * 365.0,
            lag / std::f64::consts::TAU * 365.0,
        );
        println!(
            "  sweeps {:?}, residuals {:?}",
            b.report.sweeps, b.report.residuals
        );
        assert!(b.report.sweeps.iter().all(|s| *s < MAX_SWEEPS));
    }
    // The annual mean as observed (NCC81 table 1: T0 14.9 °C, T2 −28.0 °C).
    let geo = Geography::uniform(64, 32, 0.0, 100.0);
    let b = bake(&geo, 1, 1);
    let coeffs = project(|x| {
        let lat = x.asin();
        insolation_harmonics(lat)[0].scale(SOLAR * coalbedo(lat)) - Complex::real(OLR_A)
    });
    let t0 = coeffs[0].re / OLR_B;
    let t2 = coeffs[2].re / (OLR_B + 6.0 * DIFFUSION);
    println!("closed form T0 {t0:.2} °C, T2 {t2:.2} °C");
    assert!((t0 - 14.9).abs() < 1.5 && (t2 + 28.0).abs() < 2.0);
    let equator = b.mean[texel(&b, 0.0, 1.0)];
    assert!((24.0..32.0).contains(&equator), "equator {equator}");
}

#[test]
fn the_function_is_periodic_in_the_year() {
    let b = earth();
    for (lon, lat) in [
        (2.0, 48.0),
        (-150.0, 3.0),
        (10.0, 23.0),
        (90.0, 62.0),
        (-70.0, -20.0),
    ] {
        for tick in [0.0, 1234.5, 30_000.0, 71_999.0] {
            let a = b.sky(dir(lon, lat), None, tick, YEAR_TICKS);
            for years in [1.0, 3.0] {
                let later = b.sky(dir(lon, lat), None, tick + years * YEAR_TICKS, YEAR_TICKS);
                for (x, y) in [
                    (a.cloud, later.cloud),
                    (a.rain, later.rain),
                    (a.snow, later.snow),
                    (a.noise, later.noise),
                ] {
                    assert!(
                        (x - y).abs() < 1e-3,
                        "{lon} {lat} at {tick}: {a:?} {later:?}"
                    );
                }
            }
            let year = (tick / YEAR_TICKS) as f32;
            let now = b.climate(dir(lon, lat), None, year);
            let next = b.climate(dir(lon, lat), None, year + 1.0);
            assert!((now.temperature - next.temperature).abs() < 1e-3);
            assert!((now.snow_lying - next.snow_lying).abs() < 1e-3);
        }
    }
}

#[test]
fn the_weather_is_a_pure_function_of_the_tick() {
    // Zooming in at tick t, or watching from t0 to t, gives the same picture: nothing is carried.
    let b = earth();
    let place = dir(-30.0, 45.0);
    let fresh = b.sky(place, None, 50_000.0, YEAR_TICKS);
    for t in 0..200 {
        b.sky(place, None, 40_000.0 + f64::from(t) * 50.0, YEAR_TICKS);
    }
    assert_eq!(b.sky(place, None, 50_000.0, YEAR_TICKS), fresh);
    // And it moves smoothly from tick to tick, through the noise layers' restarts.
    let mut last = b.sky(place, None, 0.0, YEAR_TICKS);
    for t in 1..6000 {
        let now = b.sky(place, None, f64::from(t) * 2.0, YEAR_TICKS);
        assert!((now.noise - last.noise).abs() < 0.12, "a jump at {t}");
        last = now;
    }
}

#[test]
fn the_same_seed_and_terrain_give_the_same_bake() {
    let geo = earth_like(64, 32, 80.0);
    let a = bake(&geo, 7, 2);
    let b = bake(&geo, 7, 2);
    assert_eq!(a.checksum(), b.checksum());
    assert_eq!(a.mean, b.mean);
    assert_eq!(a.snow, b.snow);
    let other_seed = bake(&geo, 8, 2);
    let other_body = bake(&geo, 7, 3);
    assert_ne!(a.pattern, other_seed.pattern);
    assert_ne!(a.pattern, other_body.pattern);
    assert_eq!(a.mean, other_seed.mean, "the climate is the geography's");
    assert_eq!(a.moisture, other_seed.moisture);
    let mut changed = geo.clone();
    changed.elevation[20 * 64 + 10] += 2.0;
    changed.land[20 * 64 + 10] = 1.0;
    assert_ne!(bake(&changed, 7, 2).checksum(), a.checksum());
}

#[test]
fn the_noise_is_normal_at_every_latitude() {
    let b = earth();
    for lat in [-70.0_f32, -20.0, 0.0, 40.0, 80.0] {
        let j = ((90.0 - lat) / 180.0 * b.height as f32) as usize;
        let row = &b.pattern[j * b.width..(j + 1) * b.width];
        let mean = row.iter().sum::<f32>() / row.len() as f32;
        let var = row.iter().map(|z| (z - mean).powi(2)).sum::<f32>() / row.len() as f32;
        assert!(
            mean.abs() < 0.3 && (0.6..1.4).contains(&var),
            "{lat}: {mean} {var}"
        );
    }
    for p in [0.01_f32, 0.1, 0.5, 0.84, 0.975] {
        let z = probit(p);
        let back = 0.5 * (1.0 + erf(z / std::f32::consts::SQRT_2));
        assert!((back - p).abs() < 1e-3, "{p}: {z}");
    }
}

/// The error function (Abramowitz & Stegun 7.1.26), for the check above.
fn erf(x: f32) -> f32 {
    let t = 1.0 / (1.0 + 0.327_591_1 * x.abs());
    let y = 1.0
        - (((((1.061_405_4 * t - 1.453_152_1) * t) + 1.421_413_7) * t - 0.284_496_74) * t
            + 0.254_829_6)
            * t
            * (-x * x).exp();
    y.copysign(x)
}

/// The Earth-like planet's climate by latitude: Earth's rain belts, dry belts and snow lines.
#[test]
fn earths_belts_and_snow_lines_fall_where_earths_do() {
    let b = earth();
    println!("bake 256x128: {:?}", b.report);
    println!(
        "zonal: ITCZ swing {:.1} deg, lag {:.0} days",
        b.zonal.swing,
        b.zonal.lag * 365.0
    );
    println!(
        "{:>5} {:>7} {:>7} {:>7} {:>6} {:>6} {:>7} {:>7}",
        "lat", "T sl", "T Jan", "T Jul", "sea", "land", "snow", "sea ice"
    );
    let mut rows = Vec::new();
    for band in (-8..=8).rev() {
        let centre = band as f32 * 10.0;
        let (lo, hi) = (centre - 5.0, centre + 5.0);
        let (mut t, mut n) = (0.0, 0.0);
        let (mut jan, mut jul, mut nl) = (0.0, 0.0, 0.0_f32);
        let (mut rain, mut rain_land) = (0.0, 0.0);
        let (mut snow, mut ns) = (0.0, 0.0_f32);
        let mut sea_snow = 0.0;
        for j in 0..b.height {
            let lat = 90.0 - (j as f32 + 0.5) * 180.0 / b.height as f32;
            if !(lo..hi).contains(&lat) {
                continue;
            }
            for i in 0..b.width {
                let k = j * b.width + i;
                let lon = (-180.0 + (i as f32 + 0.5) * 360.0 / b.width as f32).to_radians();
                t += b.mean[k];
                n += 1.0;
                let year_rain: f32 = (0..12)
                    .map(|m| {
                        b.climate_at(lat, lon, None, (m as f32 + 0.5) / 12.0)
                            .rain_chance
                    })
                    .sum::<f32>()
                    / 12.0;
                if b.land[k] > 0.5 {
                    jan += b.climate_at(lat, lon, None, 0.82).temperature;
                    jul += b.climate_at(lat, lon, None, 0.32).temperature;
                    rain_land += year_rain;
                    nl += 1.0;
                    if b.elevation[k] < 1.0 {
                        snow += b.snow[k].length();
                        ns += 1.0;
                    }
                } else {
                    sea_snow += b.snow[k].length();
                    rain += year_rain;
                }
            }
        }
        let row = (
            centre,
            t / n,
            jan / nl.max(1.0),
            jul / nl.max(1.0),
            rain / (n - nl).max(1.0),
            rain_land / nl.max(1.0),
            if ns > 0.0 { snow / ns } else { f32::NAN },
            sea_snow / (n - nl).max(1.0),
        );
        println!(
            "{:>5.0} {:>7.1} {:>7.1} {:>7.1} {:>6.3} {:>6.3} {:>7.2} {:>7.2}",
            row.0, row.1, row.2, row.3, row.4, row.5, row.6, row.7
        );
        rows.push(row);
    }
    let at = |lat: f32| rows.iter().find(|r| r.0 == lat).unwrap();
    // Rain belt at the equator, dry belts near 20–30°, storm tracks near 40–60°.
    let wet = at(0.0).4;
    for dry in [20.0, -20.0, 30.0, -30.0] {
        assert!(
            at(dry).4 < wet / 3.0,
            "dry belt {dry}: {} vs {wet}",
            at(dry).4
        );
    }
    for (track, dry) in [(50.0, 20.0), (-50.0, -20.0)] {
        assert!(at(track).4 > 2.0 * at(dry).4, "storm track {track}");
        assert!(
            (0.06..0.16).contains(&at(track).4),
            "a tenth of the time at {track}"
        );
    }
    // Temperatures: hot tropics, cold poles; continental winters at 50–60° N.
    assert!((23.0..32.0).contains(&at(0.0).1));
    assert!(at(80.0).1 < -5.0 && at(-80.0).1 < -5.0);
    assert!(at(60.0).2 < -10.0, "Siberian winter {}", at(60.0).2);
    assert!(at(60.0).3 > 5.0, "and summer {}", at(60.0).3);
    // Snow lines on low land: none in the subtropics, a season in the middle latitudes, most of
    // the year near 70° N.
    assert_eq!(at(20.0).6, 0.0);
    assert!(at(30.0).6 < 0.05);
    assert!((0.05..0.5).contains(&at(50.0).6), "50N {}", at(50.0).6);
    assert!(at(70.0).6 > 0.5, "70N {}", at(70.0).6);
}

#[test]
fn inland_seasons_swing_harder_and_earlier_than_coastal_ones() {
    let b = earth();
    let season = |lon: f32, lat: f32| {
        let k = texel(b, lon, lat);
        let [re, im] = b.cycle[k];
        let warmest = (-im.atan2(re) / TAU).rem_euclid(1.0);
        (re.hypot(im), warmest)
    };
    let inland = season(90.0, 50.0);
    let coast = season(2.0, 50.0);
    let sea = season(-30.0, 50.0);
    println!("50N amplitude, warmest: inland {inland:?}, coast {coast:?}, sea {sea:?}");
    assert!(inland.0 > coast.0 + 4.0 && coast.0 > sea.0);
    assert!(inland.1 < coast.1 && coast.1 <= sea.1, "inland warms first");
    // Warmest about a month after the solstice inland, two to three or more out at sea.
    assert!((0.25..0.36).contains(&inland.1) && (0.4..0.6).contains(&sea.1));
}

#[test]
fn a_mountain_whitens_before_the_plain_beside_it() {
    let b = earth();
    let first_snow = |lon: f32, lat: f32, height: Option<f32>| {
        (0..365)
            .map(|d| 0.5 + d as f32 / 365.0)
            .find(|year| b.climate(dir(lon, lat), height, *year).snow_lying > 0.5)
    };
    let mountain = first_snow(-112.0, 42.0, None);
    let plain = first_snow(-98.0, 42.0, None);
    println!("first snow (share of the year from 0.5): mountain {mountain:?}, plain {plain:?}");
    let k = texel(b, -112.0, 42.0);
    println!(
        "mountain {:.1} tiles {:?}, plain {:.1} tiles {:?}",
        b.elevation[k],
        b.snow[k],
        b.elevation[texel(b, -98.0, 42.0)],
        b.snow[texel(b, -98.0, 42.0)]
    );
    let mountain = mountain.expect("snow on the mountain");
    assert!(plain.is_none_or(|p| mountain < p - 0.02));
    assert!(b.snow[k].length() > b.snow[texel(b, -98.0, 42.0)].length());
    // A ridge seen close, higher than its texel, whitens before the texel's ground.
    let ridge = first_snow(-98.0, 42.0, Some(4.0)).expect("snow on a high ridge");
    assert!(plain.is_none_or(|p| ridge < p - 0.02));
    // In spring and autumn the Alps are white while the plains beside them are green.
    let both = (0..48).map(|m| m as f32 / 48.0).filter(|year| {
        let alps = b.climate(dir(10.0, 46.2), None, *year);
        let plain = b.climate(dir(20.0, 46.5), None, *year);
        alps.snow_lying > 0.5 && plain.snow_lying == 0.0 && plain.green > 0.3
    });
    assert!(both.count() >= 3, "white mountains over green plains");
}

#[test]
fn a_desert_rains_less_than_a_coast_at_the_same_latitude() {
    let b = earth();
    let year_rain = |lon: f32, lat: f32| {
        (0..12)
            .map(|m| {
                b.climate(dir(lon, lat), None, (m as f32 + 0.5) / 12.0)
                    .rain_chance
            })
            .sum::<f32>()
            / 12.0
    };
    let sahara = year_rain(10.0, 24.0);
    let florida = year_rain(-81.0, 27.0);
    let atlantic = year_rain(-40.0, 25.0);
    let patagonia = year_rain(-67.0, -45.0);
    let chile = year_rain(-73.5, -45.0);
    println!("rain: Sahara {sahara:.3}, Florida {florida:.3}, sea {atlantic:.3}");
    println!("rain: Patagonia (lee) {patagonia:.3}, Chile (windward) {chile:.3}");
    assert!(sahara < 0.5 * florida && sahara < 0.5 * atlantic);
    assert!(patagonia < 0.6 * chile, "the Andes' rain shadow");
    let s = b.climate(dir(10.0, 24.0), None, 0.3);
    assert!(s.arid > 0.9 && s.green < 0.1, "a desert is bare: {s:?}");
    // In general: land within 300 km of the sea rains more than land over 1,500 km inland
    // (coasts of the dry belts are wet on the east, where the trades come in, and dry on the west).
    let (mut near, mut nn, mut far, mut nf) = (0.0, 0.0, 0.0, 0.0);
    for j in 0..b.height {
        let lat = 90.0 - (j as f32 + 0.5) * 180.0 / b.height as f32;
        if !(15.0..32.0).contains(&lat.abs()) {
            continue;
        }
        for i in 0..b.width {
            let k = j * b.width + i;
            if b.land[k] < 0.5 {
                continue;
            }
            let lon = -180.0 + (i as f32 + 0.5) * 360.0 / b.width as f32;
            let km = b.sea_distance[k] * 6371.0;
            if km < 300.0 {
                near += year_rain(lon, lat);
                nn += 1.0;
            } else if km > 1500.0 {
                far += year_rain(lon, lat);
                nf += 1.0;
            }
        }
    }
    assert!(
        far / nf < 0.8 * near / nn,
        "inland {} coast {}",
        far / nf,
        near / nn
    );
}

/// The owner's amounts: rain about a tenth of the time in the middle latitudes, cloud
/// about a third, storms rare; and the weather's shares are the climate's chances.
#[test]
fn rain_comes_now_and_then_and_storms_rarely() {
    let b = earth();
    // A whole latitude circle (land or sea) over a year: the weather of one place changes
    // slowly and repeats every year, so one place alone is a small sample.
    let shares = |lat: f32, land: Option<bool>| {
        let (mut c, mut want, mut n) = ([0.0_f32; 4], 0.0, 0.0);
        for i in 0..72 {
            let lon = -177.5 + 5.0 * i as f32;
            if let Some(land) = land
                && (b.land[texel(b, lon, lat)] > 0.5) != land
            {
                continue;
            }
            for k in 0..400 {
                let tick = f64::from(k) * 180.09 + f64::from(i) * 7.0;
                let s = b.sky(dir(lon, lat), None, tick, YEAR_TICKS);
                let year = (tick / YEAR_TICKS) as f32;
                want += b.climate(dir(lon, lat), None, year).rain_chance;
                c[0] += f32::from(s.cloud > 0.5);
                c[1] += f32::from(s.rain + s.snow > 0.5);
                c[2] += f32::from(s.storm > 0.5);
                c[3] += f32::from(s.snow > 0.5);
                n += 1.0;
            }
        }
        let s = c.map(|v| v / n);
        (s, want / n)
    };
    let mut report = String::new();
    let mut row = |name: &str, lat: f32, land: Option<bool>| {
        let (s, want) = shares(lat, land);
        report.push_str(&format!(
            "{name:22} cloud {:.2} rain/snow {:.3} (chance {want:.3}) storm {:.3} snow {:.3}\n",
            s[0], s[1], s[2], s[3]
        ));
        assert!(
            (s[1] - want).abs() < 0.03,
            "{name}: share {} chance {want}",
            s[1]
        );
        s
    };
    let north = row("45N land", 45.0, Some(true));
    let north_sea = row("45N sea", 45.0, Some(false));
    let south = row("45S sea", -45.0, Some(false));
    let tropics = row("3N sea", 3.0, Some(false));
    let tropical_land = row("0 land", 0.0, Some(true));
    let deserts = row("24N land", 24.0, Some(true));
    let north_land = row("62N land", 62.0, Some(true));
    println!("{report}");
    for s in [north, north_sea, south] {
        assert!((0.04..0.16).contains(&s[1]), "rain {s:?}");
        assert!((0.15..0.5).contains(&s[0]), "cloud {s:?}");
        assert!(s[2] < 0.01, "storms {s:?}");
    }
    assert!(tropics[1] > north_sea[1] && tropical_land[1] > 0.6 * north[1]);
    assert!(
        tropics[2] < 0.1 && tropics[2] > 0.0,
        "tropical storms now and then"
    );
    assert!(deserts[1] < 0.03, "the deserts stay dry");
    assert!(north_land[3] > 0.0, "snow falls in the north");
}

/// The second harmonic of the year (§3.4): a few kelvin at high latitudes only.
#[test]
fn the_second_harmonic_matters_only_near_the_poles() {
    let b = earth();
    println!("second harmonic, K: {:?}", b.report.second_harmonic);
    assert!(b.report.second_harmonic[1] < 6.0);
    for j in 0..b.height {
        let lat = 90.0 - (j as f32 + 0.5) * 180.0 / b.height as f32;
        if lat.abs() < 45.0 {
            for k in j * b.width..(j + 1) * b.width {
                assert!(b.cycle2[k][0].hypot(b.cycle2[k][1]) < 1.5, "{lat}");
            }
        }
    }
}

/// The bake at the size the game would use (512 × 256, solved on 128 × 64): its sweeps, times
/// and memory. Slow in a debug build; run with `--release --ignored`.
#[test]
#[ignore]
fn bake_at_full_size() {
    let geo = earth_like(512, 256, 100.0);
    for run in 0..3 {
        let started = std::time::Instant::now();
        let b = bake(&geo, 1, 3);
        println!(
            "run {run}: {:.0} ms, {:?}",
            started.elapsed().as_secs_f64() * 1e3,
            b.report
        );
        if run == 0 {
            println!("checksum {:016x}", b.checksum());
        }
    }
}

/// Winter comes half a year apart in the two hemispheres, and not at all at the equator.
#[test]
fn the_hemispheres_keep_opposite_winters() {
    let b = earth();
    let north = dir(90.0, 50.0);
    let south = dir(135.0, -28.0);
    let equator = dir(20.0, 1.0);
    let deepest = |place: [f32; 3]| {
        (0..48)
            .map(|m| m as f32 / 48.0)
            .max_by(|a, c| b.winter(place, *a).total_cmp(&b.winter(place, *c)))
            .unwrap()
    };
    let (n, s) = (deepest(north), deepest(south));
    println!(
        "deepest winter: north {n:.3} ({:.3}), south {s:.3} ({:.3})",
        b.winter(north, n),
        b.winter(south, s)
    );
    assert!(b.winter(north, n) > 0.9 && b.winter(south, s) > 0.5);
    let apart = (n - s).rem_euclid(1.0);
    assert!((0.35..0.65).contains(&apart), "half a year apart: {apart}");
    assert_eq!(b.winter(north, (n + 0.5).fract()), 0.0);
    for m in 0..24 {
        assert_eq!(
            b.winter(equator, m as f32 / 24.0),
            0.0,
            "no winter at the equator"
        );
    }
    // Winter where the snow lies: the north's deepest winter whitens its low land.
    assert!(b.climate(north, None, n).snow_lying > 0.5);
}

/// The static images hold the fields as the renderer uploads them.
#[test]
fn the_static_images_hold_the_fields() {
    let b = earth();
    let [first, second, third] = b.static_texels();
    let k = texel(b, 88.0, 31.0);
    assert_eq!(
        first[k],
        [
            b.mean[k],
            b.cycle[k][0],
            b.cycle[k][1],
            b.elevation[k].max(0.0)
        ]
    );
    assert_eq!(second[k][2], b.moisture[k] * b.lift[k]);
    assert_eq!(
        third[k],
        [b.snow_fit[k][0], b.snow_fit[k][1], b.pattern[k], b.land[k]]
    );
    let layers = b.noise_layers(12_345.0, YEAR_TICKS);
    let weights: f32 = layers.iter().map(|l| l.weight).sum();
    assert!(
        (weights - 1.0).abs() < 1e-4,
        "the two layers always sum to one"
    );
}

/// In winter, colder and more poleward land holds at least as much snow as the land equatorward
/// of it, even deep inside a dry polar continent far from the sea's moisture, and the poles
/// whiten completely.
#[test]
fn snow_never_thins_towards_a_colder_pole() {
    let mut geo = Geography::uniform(128, 64, 0.0, 100.0);
    for j in 0..geo.height {
        let lat = 90.0 - (j as f32 + 0.5) * 180.0 / geo.height as f32;
        if !(-42.0..=62.0).contains(&lat) {
            for i in 0..geo.width {
                geo.land[j * geo.width + i] = 1.0;
            }
        }
    }
    let b = bake(&geo, 1, 3);
    // Zonal means of (snow lying, temperature) along a parallel.
    let zonal = |lat: f32, year: f32| {
        let n = 36;
        let (mut snow, mut t) = (0.0, 0.0);
        for k in 0..n {
            let lon = (k as f32 * 360.0 / n as f32 - 180.0).to_radians();
            let c = b.climate_at(lat, lon, None, year);
            snow += c.snow_lying;
            t += c.temperature;
        }
        (snow / n as f32, t / n as f32)
    };
    let mut deepest = [0.0_f32; 2];
    for m in 0..24 {
        let year = m as f32 / 24.0;
        for (side, lats) in [
            &[65.0, 70.0, 75.0, 80.0, 85.0, 89.0][..],
            &[
                -45.0, -50.0, -55.0, -60.0, -65.0, -70.0, -75.0, -80.0, -85.0, -89.0,
            ],
        ]
        .iter()
        .enumerate()
        {
            let bands: Vec<(f32, f32)> = lats.iter().map(|lat| zonal(*lat, year)).collect();
            for (k, pair) in bands.windows(2).enumerate() {
                let [(snow, t), (pole_snow, pole_t)] = [pair[0], pair[1]];
                if pole_t <= t && pole_t <= -3.0 {
                    assert!(
                        pole_snow >= snow - 0.02,
                        "year {year}: {} has {snow:.2} snow at {t:.1} °C, {} only {pole_snow:.2} \
                         at {pole_t:.1} °C",
                        lats[k],
                        lats[k + 1],
                    );
                }
            }
            deepest[side] = deepest[side].max(bands[bands.len() - 1].0);
        }
    }
    assert!(
        deepest.iter().all(|d| *d > 0.95),
        "a white winter at both poles {deepest:?}"
    );
}
