// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! One periodic climate function per planet: temperature, the chance of rain, cloud and storms,
//! snow lying and the tone of the vegetation at any place and moment, as a pure function of the
//! planet and the tick. Presentation only: nothing in play reads it. The derivation, every
//! constant and its source, and what was simplified are in `app/docs/climate-model.md`; the
//! section numbers below are that document's. Pure maths (no graphics, no threads, no clocks):
//! this is the CPU reference the renderer's shaders mirror.
//!
//! - **Bake** ([`bake`], once per planet, from its geography and the match's seed only): the
//!   seasonal energy-balance temperature solved in the frequency domain (the annual mean and the
//!   yearly harmonic, each a steady elliptic equation with diffusion, §3), the moisture carried
//!   along the zonal winds with orographic rain and rain shadow (§4), the snow season of each
//!   texel from a year of snowfall and melt (§6), and the weather noise ranked to a normal
//!   distribution (§5).
//! - **Evaluation** ([`Baked::climate`], [`Baked::sky`]): pointwise, a few cosines and
//!   exponentials of the year's phase and one advected noise; nothing carried between frames.
//!
//! Places are unit directions of the planet's frame as the renderer draws it: +y is the north
//! (the renderer's `Season` convention), longitude `atan2(z, x)`.

pub mod earth;
pub mod noise;
pub mod solve;

use std::f32::consts::TAU;

pub use noise::smoothstep;
use solve::{Complex, Grid, Problem};

// --- §2 Energy balance (North, Cahalan & Coakley 1981, appendix I) -------------------------

/// The solar constant divided by four, W m⁻² (NCC81 §2: 335).
pub const SOLAR: f64 = 335.0;
/// Outgoing long-wave radiation `A + B·T` (T in °C): the intercept, W m⁻² (NCC81).
pub const OLR_A: f64 = 203.3;
/// See [`OLR_A`]: the slope, W m⁻² K⁻¹ (NCC81).
pub const OLR_B: f64 = 2.09;
/// Heat diffusion on the unit sphere, W m⁻² K⁻¹ (NCC81: D/B = 0.310).
pub const DIFFUSION: f64 = 0.649;
/// The co-albedo `a0 + a2·P2(sin φ)`, fixed in time (NCC81's Legendre fit; no snow feedback).
pub const COALBEDO_0: f64 = 0.681;
/// See [`COALBEDO_0`].
pub const COALBEDO_2: f64 = -0.202;
/// The heat capacity over land, W yr m⁻² K⁻¹: about the atmospheric column (NCC81: 0.16 B yr).
pub const CAPACITY_LAND: f64 = 0.16 * OLR_B;
/// The heat capacity over the sea: a 75 m mixed layer (NCC81: 4.7 B yr).
pub const CAPACITY_SEA: f64 = 4.7 * OLR_B;
/// Heat carried along the latitude circles by the mean wind, W m⁻² K⁻¹ per radian of arc, in
/// the westerlies (a share of it westward in the trades and polar easterlies, [`zonal_wind`]):
/// air from the sea keeps west coasts mild for about 0.5 rad inland in the annual mean (B/v),
/// the eastern sides of continents continental (§3.3). The atmospheric column's heat
/// capacity (about 10⁷ J m⁻² K⁻¹) carried at an effective 2 m/s over Earth's radius.
pub const ADVECTION: f64 = 3.0;
/// The heat capacity of the polar seas under their ice, W yr m⁻² K⁻¹: the ice cuts the mixed
/// layer off, so they behave nearly as land (§3.2). Poleward of [`ICE_SEA_LAT`], fading in over
/// 10° (the present ice edge NCC81 fix their co-albedo with, about 72°).
pub const CAPACITY_ICE: f64 = 2.0 * CAPACITY_LAND;
/// See [`CAPACITY_ICE`], degrees.
pub const ICE_SEA_LAT: f64 = 72.0;
/// The axis tilt every planet shares, degrees (Earth's).
pub const OBLIQUITY_DEG: f64 = 23.44;
/// Samples of the year the insolation's harmonics are taken from.
const YEAR_SAMPLES: usize = 96;
/// The solve grid is the static grid divided by this in each direction.
pub const SOLVE_DIV: usize = 4;
/// The solve stops when no cell moves by more than this in a sweep, kelvin.
pub const TOLERANCE: f64 = 1e-4;
/// Most sweeps of one solve.
pub const MAX_SWEEPS: u32 = 3000;

/// The fall of temperature with height, kelvin per tile of the game's relief: the standard
/// atmosphere's 6.5 K/km (ICAO) over [`METRES_PER_TILE`].
pub const LAPSE: f32 = 6.5e-3 * METRES_PER_TILE;
/// Metres one tile of relief stands for: the game's 5 tiles of relief (public `RELIEF`) as 4 km.
pub const METRES_PER_TILE: f32 = 800.0;

// --- §4 Rain -------------------------------------------------------------------------------

/// The chance of rain everywhere, before the bands.
pub const RAIN_BASE: f32 = 0.035;
/// The chance of rain added at the heart of the rain belt that follows the sun (ITCZ).
pub const RAIN_ITCZ: f32 = 0.33;
/// The half-width of the rain belt, degrees.
pub const ITCZ_WIDTH: f32 = 9.0;
/// The dry belts' latitude, degrees, and how far they follow the rain belt (Hadley cell edges).
pub const DRY_LAT: f32 = 27.0;
/// See [`DRY_LAT`]: their half-width, degrees, and how much of the rain they take away.
pub const DRY_WIDTH: f32 = 9.0;
pub const DRY_DEPTH: f32 = 0.7;
/// Storm tracks: latitude, poleward shift in summer, half-width (degrees), the chance of rain
/// they add in winter and how much less in summer.
pub const TRACK_LAT: f32 = 48.0;
pub const TRACK_SHIFT: f32 = 4.0;
pub const TRACK_WIDTH: f32 = 15.0;
pub const TRACK_RAIN: f32 = 0.09;
pub const TRACK_SUMMER: f32 = 0.03;
/// The rain belt's swing, degrees: a base and more with land in the tropics (land heats more and
/// pulls it farther, Lindzen & Hou 1988).
const ITCZ_SWING: f32 = 6.0;
const ITCZ_SWING_LAND: f32 = 10.0;
/// The most chance of rain anywhere.
pub const RAIN_MOST: f32 = 0.6;

/// The e-folding distance of moisture carried over land by the wind, radians of arc (about
/// 5,700 km on Earth: the scale of continental moisture transport, van der Ent & Savenije 2011).
pub const MOIST_LENGTH: f64 = 0.9;
/// The most of the rain that wet land gives back to the air (recycling), where the bands' rain
/// is heavy: it lengthens the moisture's reach over the tropical forests (§4.2).
const RECYCLING: f64 = 0.6;
/// The e-folding distance of the moisture of any nearby coast, radians (about 640 km), and the
/// share of the sea's it gives.
pub const COAST_LENGTH: f64 = 0.1;
const COAST_SHARE: f32 = 0.8;
/// The moisture rained out per tile of climb along the wind: a drying ratio of 30 % for each
/// 800 m (Smith & Barstad 2004; Kirshbaum & Smith 2008 report 0.3–0.5 for 1–3 km ridges).
pub const OROGRAPHIC: f32 = 0.35;
/// Upslope along the wind (tiles a tile) at which orographic rain is full, how much it adds,
/// and how much the downslope behind a ridge takes away.
const UPSLOPE_FULL: f32 = 0.3;
const UPSLOPE_GAIN: f32 = 1.5;
const LEE_LOSS: f32 = 0.4;

/// Cloud is more frequent than rain: `0.06 + 2.4 × rain` (rain a tenth of the time, cloud
/// about a third: the owner's amounts).
pub const CLOUD_BASE: f32 = 0.06;
pub const CLOUD_PER_RAIN: f32 = 2.4;
pub const CLOUD_MOST: f32 = 0.92;
/// The share of rain that is a thunderstorm where it is hot (from 16 to 28 °C).
pub const STORM_SHARE: f32 = 0.12;

// --- §6 Snow and vegetation ------------------------------------------------------------------

/// Precipitation while it rains or snows, mm of water a day (so a chance of 0.1 is 730 mm a
/// year, a temperate climate's).
pub const RAIN_RATE: f32 = 20.0;
/// Half of precipitation falls as snow at this temperature, °C, from all snow 1.5 °C below to all
/// rain 1.5 °C above (Jennings et al. 2018).
pub const RAIN_SNOW: f32 = 1.0;
pub const RAIN_SNOW_RAMP: f32 = 1.5;
/// The degree-day melt factor, mm a day a kelvin (Hock 2003: 3–6 for snow).
pub const DEGREE_DAY: f32 = 4.0;
/// Snow lies once this much water is on the ground, mm.
pub const SNOW_LYING: f32 = 5.0;
/// The least precipitation a day, mm of water, wherever the weather's rain chance gives less:
/// the polar deserts still get 50–250 mm a year as fine snow, so ground that freezes for weeks
/// whitens however far it lies from the sea (without it the driest, coldest land stayed bare).
pub const TRACE_FALL: f32 = 0.3;
/// Steps of the year the snow is integrated over.
pub const SNOW_STEPS: usize = 64;
/// Days of the climate's year.
pub const DAYS: f32 = 365.0;

// --- §5 Weather ------------------------------------------------------------------------------

/// Weather cycles in a year: each noise layer is carried by the wind for one cycle (1/24 of the
/// year, 150 game seconds in the 12-day year), then starts again elsewhere, so the weather is
/// periodic in the year.
pub const CYCLES_PER_YEAR: u32 = 24;
/// How far north or south of its own latitude a cycle reads the noise, degrees.
pub const NOISE_ROWS_DEG: f32 = 6.0;
/// Ticks of the game's year with the default day (the renderer's `YEAR_DAYS`, 12, times 6,000).
pub const YEAR_TICKS: f64 = 72_000.0;
/// How sharply cloud, precipitation and storms switch on as the weather noise passes their
/// thresholds: half-widths of the smooth steps, in standard deviations of the noise (§5.3).
pub const CLOUD_SOFT: f32 = 0.25;
/// See [`CLOUD_SOFT`].
pub const PRECIP_SOFT: f32 = 0.2;
/// See [`CLOUD_SOFT`].
pub const STORM_SOFT: f32 = 0.15;
/// Half-width of the smooth step of snow lying about its limit, kelvin (§6.2).
pub const SNOW_SOFT: f32 = 0.75;
/// The yearly swing of temperature (amplitude, kelvin) from which a place has a winter
/// ([`Baked::winter`]); half of it has none.
pub const WINTER_SWING: f32 = 2.0;
/// Latitudes (degrees from the equator) over which winter sets in: none nearer the equator
/// than the first, full beyond the second.
pub const WINTER_LAT: (f32, f32) = (18.0, 30.0);

/// What a planet's geography is, on a latitude-longitude grid (rows from the north pole).
#[derive(Clone, Debug, PartialEq)]
pub struct Geography {
    /// Columns of longitude from −180°.
    pub width: usize,
    /// Rows of latitude from +90°.
    pub height: usize,
    /// Height of the ground above sea level, tiles (0 at sea).
    pub elevation: Vec<f32>,
    /// The share of each texel that is land, 0 to 1.
    pub land: Vec<f32>,
    /// The planet's radius, tiles.
    pub radius: f32,
}

impl Geography {
    /// A flat planet with `land` share everywhere (an ocean planet with 0).
    pub fn uniform(width: usize, height: usize, land: f32, radius: f32) -> Geography {
        Geography {
            width,
            height,
            elevation: vec![0.0; width * height],
            land: vec![land; width * height],
            radius,
        }
    }

    fn grid(&self) -> Grid {
        Grid {
            width: self.width,
            height: self.height,
        }
    }
}

/// The rain belt that follows the sun.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zonal {
    /// How far north and south of the equator it swings, degrees.
    pub swing: f32,
    /// How long after the solstice it is farthest out, a share of the year (the thermal lag of
    /// the tropics, from the solve).
    pub lag: f32,
}

impl Zonal {
    /// How far into the northern summer the climate is: `sin 2π(τ − lag)`, 1 at its height.
    pub fn summer(&self, year: f32) -> f32 {
        (TAU * (year - self.lag)).sin()
    }

    /// The rain belt's latitude at `year`, degrees north.
    pub fn itcz(&self, year: f32) -> f32 {
        self.swing * self.summer(year)
    }

    /// The chance of rain of the latitude `lat` (degrees north) at `year` over the open sea:
    /// the rain belt, the dry belts beside it and the storm tracks (§4.1).
    pub fn rain(&self, lat: f32, year: f32) -> f32 {
        let s = self.summer(year);
        let itcz = self.swing * s;
        let gauss = |x: f32| (-x * x).exp();
        let belt = gauss((lat - itcz) / ITCZ_WIDTH);
        let dry = gauss((lat - DRY_LAT - 0.5 * itcz) / DRY_WIDTH)
            .max(gauss((lat + DRY_LAT - 0.5 * itcz) / DRY_WIDTH));
        let north = (TRACK_RAIN - TRACK_SUMMER * s)
            * gauss((lat - (TRACK_LAT + TRACK_SHIFT * s)) / TRACK_WIDTH);
        let south = (TRACK_RAIN + TRACK_SUMMER * s)
            * gauss((lat + (TRACK_LAT - TRACK_SHIFT * s)) / TRACK_WIDTH);
        (RAIN_BASE + RAIN_ITCZ * belt + north + south) * (1.0 - DRY_DEPTH * dry)
    }

    /// The annual mean of [`Zonal::rain`] at latitude `lat`, from [`MEAN_RAIN_SAMPLES`] moments.
    pub fn mean_rain(&self, lat: f32) -> f32 {
        (0..MEAN_RAIN_SAMPLES)
            .map(|m| self.rain(lat, (m as f32 + 0.5) / MEAN_RAIN_SAMPLES as f32))
            .sum::<f32>()
            / MEAN_RAIN_SAMPLES as f32
    }
}

/// Moments of the year [`Zonal::mean_rain`] averages.
pub const MEAN_RAIN_SAMPLES: usize = 12;

/// How much of the wind at latitude `lat` (degrees) blows from the west: the westerlies between
/// about 30° and 62°; trade winds and polar easterlies elsewhere.
pub fn westerly(lat: f32) -> f32 {
    let a = lat.abs();
    smoothstep(26.0, 34.0, a) * (1.0 - smoothstep(58.0, 66.0, a))
}

/// The mean zonal wind at latitude `lat` (degrees), −1 to 1, east positive: the westerlies, and
/// a weaker flow westward in the trades and polar easterlies.
pub fn zonal_wind(lat: f32) -> f32 {
    let west = westerly(lat);
    west - 0.4 * (1.0 - west)
}

/// How far the weather moves east in one cycle at latitude `lat`, degrees of longitude (§5):
/// trades west, westerlies east, polar easterlies west, differential and smooth.
pub fn drift_deg(lat: f32) -> f32 {
    let a = lat.abs();
    -15.0 * (1.0 - smoothstep(24.0, 34.0, a))
        + 35.0 * smoothstep(26.0, 36.0, a) * (1.0 - smoothstep(58.0, 68.0, a))
        - 10.0 * smoothstep(62.0, 72.0, a)
}

/// The daily mean insolation at latitude `lat` (radians) with the sun's declination `decl`, in
/// units of [`SOLAR`] (its mean over the sphere and the year is 1).
pub fn insolation(lat: f64, decl: f64) -> f64 {
    let c = (-lat.tan() * decl.tan()).clamp(-1.0, 1.0);
    let h0 = c.acos();
    4.0 / std::f64::consts::PI * (h0 * lat.sin() * decl.sin() + lat.cos() * decl.cos() * h0.sin())
}

/// The sun's declination at the share of the year `year` (0 the northern spring), radians.
pub fn declination(year: f64) -> f64 {
    (OBLIQUITY_DEG.to_radians().sin() * (std::f64::consts::TAU * year).sin()).asin()
}

/// The insolation at latitude `lat` (radians) as its annual mean and its first two harmonics:
/// `s(τ) = s̄ + Re(ŝ₁ e^{iωτ} + ŝ₂ e^{2iωτ})`.
pub fn insolation_harmonics(lat: f64) -> [Complex; 3] {
    let mut out = [Complex::default(); 3];
    for m in 0..YEAR_SAMPLES {
        let year = (m as f64 + 0.5) / YEAR_SAMPLES as f64;
        let s = insolation(lat, declination(year));
        for (k, slot) in out.iter_mut().enumerate() {
            let angle = -std::f64::consts::TAU * k as f64 * year;
            let weight = if k == 0 { 1.0 } else { 2.0 };
            *slot = *slot + Complex::new(angle.cos(), angle.sin()).scale(weight * s);
        }
    }
    out.map(|c| c.scale(1.0 / YEAR_SAMPLES as f64))
}

/// The co-albedo at latitude `lat`, radians.
pub fn coalbedo(lat: f64) -> f64 {
    COALBEDO_0 + COALBEDO_2 * solve::legendre(2, lat.sin())
}

/// The snow season of a texel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SnowSeason {
    /// No snow lies in any year.
    None,
    /// Snow lies all year.
    Always,
    /// Snow settles at `settle` and is gone at `gone` (shares of the year, the season may wrap
    /// past the year's end).
    Between {
        /// When it settles.
        settle: f32,
        /// When it is gone.
        gone: f32,
    },
}

impl SnowSeason {
    /// How much of the year snow lies.
    pub fn length(&self) -> f32 {
        match *self {
            SnowSeason::None => 0.0,
            SnowSeason::Always => 1.0,
            SnowSeason::Between { settle, gone } => (gone - settle).rem_euclid(1.0),
        }
    }
}

/// Times and sizes of one bake.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BakeReport {
    /// Sweeps of the annual mean's solve, the yearly harmonic's and the second harmonic's.
    pub sweeps: [u32; 3],
    /// Their residuals at the end, W m⁻².
    pub residuals: [f64; 3],
    /// The largest amplitude of the second harmonic, kelvin, over the cells whose temperature
    /// crosses freezing during the year (where it could change rain into snow), and anywhere.
    pub second_harmonic: [f64; 2],
    /// Bytes the baked fields hold.
    pub bytes: usize,
}

/// A planet's baked climate: every field fixed for the planet, on the static grid.
#[derive(Clone, Debug, PartialEq)]
pub struct Baked {
    /// Columns of the static grid.
    pub width: usize,
    /// Rows of the static grid.
    pub height: usize,
    /// The grid the temperature was solved on.
    pub solve: Grid,
    /// The planet's radius, tiles.
    pub radius: f32,
    /// The annual mean temperature at sea level, °C.
    pub mean: Vec<f32>,
    /// The yearly harmonic of temperature: `T = mean + re·cos 2πτ − im·sin 2πτ + …`.
    pub cycle: Vec<[f32; 2]>,
    /// The half-yearly harmonic: `… + re₂·cos 4πτ − im₂·sin 4πτ` (§3.4).
    pub cycle2: Vec<[f32; 2]>,
    /// Height of the ground, tiles (as the geography's).
    pub elevation: Vec<f32>,
    /// Land share, as the geography's.
    pub land: Vec<f32>,
    /// Moisture brought in by the winds and from the coasts, 0 to 1 (1 at sea).
    pub moisture: Vec<f32>,
    /// Orographic factor on the chance of rain: above 1 upslope, below behind ridges.
    pub lift: Vec<f32>,
    /// Distance to the nearest sea, radians of arc.
    pub sea_distance: Vec<f32>,
    /// The snow season of each texel at its own height.
    pub snow: Vec<SnowSeason>,
    /// The snow season as a lag (share of the year) and a limit (°C) on the lagged temperature,
    /// for each pixel's own height (§6.2).
    pub snow_fit: Vec<[f32; 2]>,
    /// Annual precipitation over the dryness limit of the Köppen B climates (§6.3).
    pub wetness: Vec<f32>,
    /// The weather noise, normal with mean 0 and deviation 1 at every latitude.
    pub pattern: Vec<f32>,
    /// The rain belt.
    pub zonal: Zonal,
    /// The seed of the weather noise.
    pub seed: u32,
    /// How the bake went.
    pub report: BakeReport,
}

/// The climate at a place and a moment.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct State {
    /// Temperature, °C.
    pub temperature: f32,
    /// The share of the time it rains or snows.
    pub rain_chance: f32,
    /// The share of the time it is cloudy.
    pub cloud_chance: f32,
    /// The share of the time there is a thunderstorm.
    pub storm_chance: f32,
    /// Snow lying, 0 to 1.
    pub snow_lying: f32,
    /// The vegetation's green: 0 bare, dormant or dried, 1 in full leaf.
    pub green: f32,
    /// How dry the place's climate is: 1 desert, 0 humid.
    pub arid: f32,
}

/// The weather at a place and a moment.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sky {
    /// Cloud, 0 to 1.
    pub cloud: f32,
    /// Rain falling.
    pub rain: f32,
    /// Snow falling.
    pub snow: f32,
    /// A thunderstorm.
    pub storm: f32,
    /// The weather noise there (normal).
    pub noise: f32,
}

/// One layer of the weather noise at a moment (§5.2).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NoiseLayer {
    /// Its weight: 0 when it starts again elsewhere, 1 half-way through its cycle.
    pub weight: f32,
    /// How far through its cycle it is, 0 to 1.
    pub phase: f32,
    /// The longitude it is read from, turned back by this, radians.
    pub offset: f32,
    /// Which row it is read from, 0 to 1: below ½ the other hemisphere's (§5.2).
    pub shift: f32,
}

impl NoiseLayer {
    /// The latitude (degrees) and longitude (radians, in (−π, π]) of the pattern this layer
    /// shows at a place: carried by the band's wind and moved to another row.
    pub fn source(&self, lat: f32, lon: f32) -> (f32, f32) {
        let drift = drift_deg(lat).to_radians();
        let at_lon = lon - drift * (self.phase - 0.5) - self.offset;
        let mirrored = if self.shift < 0.5 { -lat } else { lat };
        let at_lat = (mirrored
            + NOISE_ROWS_DEG * (4.0 * self.shift - 1.0 - 2.0 * f32::from(self.shift >= 0.5)))
        .clamp(-89.0, 89.0);
        let wrapped = (at_lon + std::f32::consts::PI).rem_euclid(TAU) - std::f32::consts::PI;
        (at_lat, wrapped)
    }
}

/// The normal quantile of `p` (Abramowitz & Stegun 26.2.23, error below 4.5·10⁻⁴).
pub fn probit(p: f32) -> f32 {
    let p = p.clamp(1e-4, 1.0 - 1e-4);
    let (q, sign) = if p < 0.5 { (p, -1.0) } else { (1.0 - p, 1.0) };
    let t = (-2.0 * q.ln()).sqrt();
    let x = t
        - (2.515_517 + 0.802_853 * t + 0.010_328 * t * t)
            / (1.0 + 1.432_788 * t + 0.189_269 * t * t + 0.001_308 * t * t * t);
    sign * x
}

/// The share of precipitation that falls as snow at `t` °C.
pub fn snow_share(t: f32) -> f32 {
    1.0 - smoothstep(RAIN_SNOW - RAIN_SNOW_RAMP, RAIN_SNOW + RAIN_SNOW_RAMP, t)
}

/// Latitude (degrees north) and longitude (radians) of a unit direction of the planet's frame.
pub fn lat_lon(dir: [f32; 3]) -> (f32, f32) {
    let l = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2])
        .sqrt()
        .max(1e-9);
    (
        (dir[1] / l).clamp(-1.0, 1.0).asin().to_degrees(),
        dir[2].atan2(dir[0]),
    )
}

/// Rounds `v` to 1/1024: the stored fields are then the same on machines whose maths
/// libraries differ in the last bit (§7).
fn quantise(v: f64) -> f32 {
    ((v * 1024.0).round() / 1024.0) as f32
}

/// Bakes the climate of the planet with `geography` in the match whose weather seed is `seed`,
/// the body `body` (the noise only; the climate comes from the geography alone).
pub fn bake(geography: &Geography, seed: u32, body: u32) -> Baked {
    let fine = geography.grid();
    let (w, h) = (fine.width, fine.height);
    assert!(w >= 8 && h >= 4 && w % SOLVE_DIV == 0 && h % SOLVE_DIV == 0);
    assert_eq!(geography.elevation.len(), w * h);
    assert_eq!(geography.land.len(), w * h);
    let coarse = Grid {
        width: w / SOLVE_DIV,
        height: h / SOLVE_DIV,
    };
    // §3: the solve grid's land share and heat capacity.
    let mut capacity = vec![0.0_f64; coarse.len()];
    for (k, c) in capacity.iter_mut().enumerate() {
        let (ci, cj) = (k % coarse.width, k / coarse.width);
        let mut land = 0.0;
        for dj in 0..SOLVE_DIV {
            for di in 0..SOLVE_DIV {
                let idx = (cj * SOLVE_DIV + dj) * w + ci * SOLVE_DIV + di;
                land += f64::from(geography.land[idx].clamp(0.0, 1.0));
            }
        }
        let land = land / (SOLVE_DIV * SOLVE_DIV) as f64;
        let ice = f64::from(smoothstep(
            (ICE_SEA_LAT - 10.0) as f32,
            ICE_SEA_LAT as f32,
            coarse.lat(cj).to_degrees().abs() as f32,
        ));
        let sea = ice * CAPACITY_ICE + (1.0 - ice) * CAPACITY_SEA;
        *c = land * CAPACITY_LAND + (1.0 - land) * sea;
    }
    let rows: Vec<[Complex; 3]> = (0..coarse.height)
        .map(|j| insolation_harmonics(coarse.lat(j)))
        .collect();
    let forcing = |k: usize| -> Vec<Complex> {
        (0..coarse.len())
            .map(|c| {
                let j = c / coarse.width;
                let absorbed = rows[j][k].scale(SOLAR * coalbedo(coarse.lat(j)));
                if k == 0 {
                    absorbed - Complex::real(OLR_A)
                } else {
                    absorbed
                }
            })
            .collect()
    };
    let advection: Vec<f64> = (0..coarse.height)
        .map(|j| ADVECTION * f64::from(zonal_wind(coarse.lat(j).to_degrees() as f32)))
        .collect();
    let solve_at = |k: usize| {
        let f = forcing(k);
        solve::solve(
            &Problem {
                grid: coarse,
                b: OLR_B,
                d: DIFFUSION,
                omega: std::f64::consts::TAU * k as f64,
                capacity: &capacity,
                forcing: &f,
                advection: &advection,
            },
            TOLERANCE,
            MAX_SWEEPS,
        )
    };
    let mean = solve_at(0);
    let first = solve_at(1);
    let second = solve_at(2);
    let mut report = BakeReport {
        sweeps: [mean.iterations, first.iterations, second.iterations],
        residuals: [mean.residual, first.residual, second.residual],
        ..BakeReport::default()
    };
    for c in 0..coarse.len() {
        let amp2 = second.field[c].abs();
        report.second_harmonic[1] = report.second_harmonic[1].max(amp2);
        let (t, a1) = (mean.field[c].re, first.field[c].abs());
        if t - a1 - amp2 < 0.0 && t + a1 + amp2 > 0.0 {
            report.second_harmonic[0] = report.second_harmonic[0].max(amp2);
        }
    }
    let zonal = zonal_from(geography, coarse, &first.field);

    // Upsample to the static grid.
    let mut baked = Baked {
        width: w,
        height: h,
        solve: coarse,
        radius: geography.radius,
        mean: Vec::with_capacity(w * h),
        cycle: Vec::with_capacity(w * h),
        cycle2: Vec::with_capacity(w * h),
        elevation: geography.elevation.clone(),
        land: geography.land.clone(),
        moisture: Vec::new(),
        lift: Vec::new(),
        sea_distance: Vec::new(),
        snow: Vec::new(),
        snow_fit: Vec::new(),
        wetness: Vec::new(),
        pattern: Vec::new(),
        zonal,
        seed,
        report: BakeReport::default(),
    };
    for j in 0..h {
        for i in 0..w {
            let x = (i as f64 + 0.5) / SOLVE_DIV as f64 - 0.5;
            let y =
                ((j as f64 + 0.5) / SOLVE_DIV as f64 - 0.5).clamp(0.0, (coarse.height - 1) as f64);
            let at = |field: &[Complex]| bilinear(field, coarse, x, y);
            baked.mean.push(quantise(at(&mean.field).re));
            let c = at(&first.field);
            baked.cycle.push([quantise(c.re), quantise(c.im)]);
            let c = at(&second.field);
            baked.cycle2.push([quantise(c.re), quantise(c.im)]);
        }
    }
    moisture(geography, &mut baked);
    snow_and_wetness(&mut baked);
    baked.pattern = noise_pattern(noise::body_seed(seed, body), w, h);
    report.bytes = baked.bytes();
    baked.report = report;
    baked
}

/// Bilinear sample of a solve-grid field at continuous cell coordinates (`x` wraps).
fn bilinear(field: &[Complex], grid: Grid, x: f64, y: f64) -> Complex {
    let (x0, y0) = (x.floor(), y.floor());
    let (tx, ty) = (x - x0, y - y0);
    let w = grid.width as i64;
    let i0 = (x0 as i64).rem_euclid(w) as usize;
    let i1 = (x0 as i64 + 1).rem_euclid(w) as usize;
    let j0 = y0 as usize;
    let j1 = (j0 + 1).min(grid.height - 1);
    let row = |j: usize| {
        let a = field[j * grid.width + i0];
        a + (field[j * grid.width + i1] - a).scale(tx)
    };
    row(j0) + (row(j1) - row(j0)).scale(ty)
}

/// The rain belt from the geography and the solved yearly harmonic: its swing grows with land
/// in the tropics, its lag is the tropics' thermal lag (§4.1).
fn zonal_from(geography: &Geography, coarse: Grid, first: &[Complex]) -> Zonal {
    let fine = geography.grid();
    let (mut land, mut area) = (0.0_f64, 0.0_f64);
    for j in 0..fine.height {
        let lat = fine.lat(j);
        if lat.to_degrees().abs() > 20.0 {
            continue;
        }
        for i in 0..fine.width {
            land += f64::from(geography.land[j * fine.width + i]) * lat.cos();
            area += lat.cos();
        }
    }
    let tropics_land = if area > 0.0 { land / area } else { 0.0 };
    // The forcing is −i in the north and +i in the south; the response turned back by it is
    // |T̂|·e^{−iδ}, δ the lag.
    let mut sum = Complex::default();
    for j in 0..coarse.height {
        let lat = coarse.lat(j).to_degrees();
        if !(5.0..=25.0).contains(&lat.abs()) {
            continue;
        }
        let turn = if lat > 0.0 {
            Complex::new(0.0, 1.0)
        } else {
            Complex::new(0.0, -1.0)
        };
        for i in 0..coarse.width {
            sum = sum + first[j * coarse.width + i] * turn;
        }
    }
    let delay = (-sum.arg()).clamp(0.0, std::f64::consts::FRAC_PI_2);
    Zonal {
        swing: ITCZ_SWING + ITCZ_SWING_LAND * tropics_land as f32,
        lag: quantise(delay / std::f64::consts::TAU),
    }
}

/// §4.2–4.3: distance to the sea, moisture carried along each row by the band's wind (two laps,
/// rained out over land and on climbs), and the orographic factor.
fn moisture(geography: &Geography, baked: &mut Baked) {
    let grid = geography.grid();
    let (w, h) = (grid.width, grid.height);
    let distance = sea_distance(geography);
    let dlam = std::f64::consts::TAU / w as f64;
    let mut moisture = vec![1.0_f32; w * h];
    let mut lift = vec![1.0_f32; w * h];
    for j in 0..h {
        let lat = grid.lat(j);
        let cos = lat.cos().max(0.2);
        let step = cos * dlam;
        let step_tiles = (f64::from(geography.radius) * step) as f32;
        // Rain-soaked land gives much of its rain back to the air.
        let band_rain = (0..12)
            .map(|m| {
                f64::from(
                    baked
                        .zonal
                        .rain(lat.to_degrees() as f32, (m as f32 + 0.5) / 12.0),
                )
            })
            .sum::<f64>()
            / 12.0;
        let recycled = RECYCLING * f64::from(smoothstep(0.05, 0.25, band_rain as f32));
        let keep = (-step * (1.0 - recycled) / MOIST_LENGTH).exp() as f32;
        let row_h = &geography.elevation[j * w..(j + 1) * w];
        let row_l = &geography.land[j * w..(j + 1) * w];
        let sweep = |east: bool| -> (Vec<f32>, Vec<f32>) {
            let mut q_out = vec![0.0; w];
            let mut lift_out = vec![1.0; w];
            let mut q = 1.0_f32;
            for lap in 0..2 {
                for k in 0..w {
                    let i = if east { k } else { w - 1 - k };
                    let back = |n: usize| {
                        if east { (i + w - n) % w } else { (i + n) % w }
                    };
                    let climb = (row_h[i] - row_h[back(1)]).max(0.0);
                    let land = row_l[i].clamp(0.0, 1.0);
                    let carried = q * keep * (-OROGRAPHIC * climb).exp();
                    q = land * carried + (1.0 - land);
                    if lap == 1 {
                        q_out[i] = q;
                        let slope = (row_h[i] - row_h[back(2)]) / (2.0 * step_tiles);
                        let up = smoothstep(0.0, UPSLOPE_FULL, slope);
                        let down = smoothstep(0.0, UPSLOPE_FULL, -slope);
                        lift_out[i] = (1.0 + UPSLOPE_GAIN * up) * (1.0 - LEE_LOSS * down);
                    }
                }
            }
            (q_out, lift_out)
        };
        let (q_e, lift_e) = sweep(true);
        let (q_w, lift_w) = sweep(false);
        let west = westerly(lat.to_degrees() as f32);
        for i in 0..w {
            let k = j * w + i;
            let land = geography.land[k].clamp(0.0, 1.0);
            let carried = west * q_e[i] + (1.0 - west) * q_w[i];
            let coast = COAST_SHARE * (-f64::from(distance[k]) / COAST_LENGTH).exp() as f32;
            moisture[k] = quantise(f64::from(land * carried.max(coast) + (1.0 - land)));
            lift[k] = quantise(f64::from(
                1.0 + land * (west * lift_e[i] + (1.0 - west) * lift_w[i] - 1.0),
            ));
        }
    }
    baked.moisture = moisture;
    baked.lift = lift;
    baked.sea_distance = distance.iter().map(|d| quantise(f64::from(*d))).collect();
}

/// Distance from each texel to the nearest texel that is mostly sea, radians of arc, by
/// Dijkstra's algorithm over the eight neighbours (infinite on a planet without sea).
fn sea_distance(geography: &Geography) -> Vec<f32> {
    use std::cmp::Reverse;
    use std::collections::BinaryHeap;
    let grid = geography.grid();
    let (w, h) = (grid.width, grid.height);
    let dphi = std::f64::consts::PI / h as f64;
    let dlam = std::f64::consts::TAU / w as f64;
    let mut dist = vec![f64::INFINITY; w * h];
    let mut heap = BinaryHeap::new();
    for (k, land) in geography.land.iter().enumerate() {
        if *land < 0.5 {
            dist[k] = 0.0;
            heap.push(Reverse((0_u64, k)));
        }
    }
    while let Some(Reverse((bits, k))) = heap.pop() {
        let d = f64::from_bits(bits);
        if d > dist[k] {
            continue;
        }
        let (i, j) = ((k % w) as i64, (k / w) as i64);
        for dj in -1..=1_i64 {
            for di in -1..=1_i64 {
                if di == 0 && dj == 0 {
                    continue;
                }
                let nj = j + dj;
                if nj < 0 || nj >= h as i64 {
                    continue;
                }
                let ni = (i + di).rem_euclid(w as i64);
                let mid = grid.lat(j as usize) + grid.lat(nj as usize);
                let ew = (0.5 * mid).cos() * dlam * di.abs() as f64;
                let ns = dphi * dj.abs() as f64;
                let nd = d + ew.hypot(ns);
                let nk = nj as usize * w + ni as usize;
                if nd < dist[nk] {
                    dist[nk] = nd;
                    heap.push(Reverse((nd.to_bits(), nk)));
                }
            }
        }
    }
    dist.into_iter().map(|d| d as f32).collect()
}

/// §6: a year of snowfall and melt at each texel's own height (started at its warmest moment,
/// one year to settle and one recorded), the season fitted to the lagged temperature, and the
/// annual precipitation against the Köppen dryness limit.
fn snow_and_wetness(baked: &mut Baked) {
    let (w, h) = (baked.width, baked.height);
    let n = baked.mean.len();
    let mut snow = Vec::with_capacity(n);
    let mut fit = Vec::with_capacity(n);
    let mut wetness = Vec::with_capacity(n);
    let days = DAYS / SNOW_STEPS as f32;
    for j in 0..h {
        let lat = (90.0 - (j as f64 + 0.5) * 180.0 / h as f64) as f32;
        for i in 0..w {
            let k = j * w + i;
            let height = baked.elevation[k].max(0.0);
            let mean = baked.mean[k] - LAPSE * height;
            let [re, im] = baked.cycle[k];
            let [re2, im2] = baked.cycle2[k];
            let amp = re.hypot(im);
            let theta = im.atan2(re);
            let wet = baked.moisture[k] * baked.lift[k];
            let warmest = (-theta / TAU).rem_euclid(1.0);
            let mut swe = 0.0_f32;
            let mut lying = [false; SNOW_STEPS];
            let mut rain_sum = 0.0;
            for year in 0..2 {
                for (m, lie) in lying.iter_mut().enumerate() {
                    let tau = warmest + (m as f32 + 0.5) / SNOW_STEPS as f32;
                    let angle = TAU * tau;
                    let t = mean + re * angle.cos() - im * angle.sin() + re2 * (2.0 * angle).cos()
                        - im2 * (2.0 * angle).sin();
                    let chance = (baked.zonal.rain(lat, tau.fract()) * wet).min(RAIN_MOST);
                    let fall = (chance * RAIN_RATE).max(TRACE_FALL) * days;
                    let melt = DEGREE_DAY * t.max(0.0) * days;
                    swe = (swe + fall * snow_share(t) - melt).clamp(0.0, 5_000.0);
                    if year == 1 {
                        *lie = swe >= SNOW_LYING;
                        rain_sum += chance;
                    }
                }
            }
            let season = season_of(&lying, warmest);
            snow.push(season);
            fit.push(fit_season(season, mean, amp, theta));
            // Köppen–Geiger: dry where annual precipitation is under 20·T + 140 mm.
            let annual = rain_sum / SNOW_STEPS as f32 * RAIN_RATE * DAYS;
            let limit = 20.0 * mean.max(0.0) + 140.0;
            wetness.push(quantise(f64::from(annual / limit)));
        }
    }
    baked.snow = snow;
    baked.snow_fit = fit;
    baked.wetness = wetness;
}

/// The longest run of lying snow over a year of steps starting at `start` (cyclic).
fn season_of(lying: &[bool; SNOW_STEPS], start: f32) -> SnowSeason {
    if lying.iter().all(|l| *l) {
        return SnowSeason::Always;
    }
    let Some(free) = lying.iter().position(|l| !*l) else {
        return SnowSeason::Always;
    };
    let (mut best, mut run_start, mut run) = ((0, 0), 0, 0);
    for k in 0..SNOW_STEPS {
        let m = (free + 1 + k) % SNOW_STEPS;
        if lying[m] {
            if run == 0 {
                run_start = m;
            }
            run += 1;
            if run > best.1 {
                best = (run_start, run);
            }
        } else {
            run = 0;
        }
    }
    if best.1 == 0 {
        return SnowSeason::None;
    }
    let at = |m: usize| (start + m as f32 / SNOW_STEPS as f32).rem_euclid(1.0);
    SnowSeason::Between {
        settle: quantise(f64::from(at(best.0))),
        gone: quantise(f64::from(at(best.0 + best.1))),
    }
}

/// The snow season as a lag and a limit on the lagged temperature `mean + amp·cos(2π(τ − lag) +
/// θ)`: below the limit snow lies (§6.2). No snow and snow all year are limits beyond the
/// temperature's range.
fn fit_season(season: SnowSeason, mean: f32, amp: f32, theta: f32) -> [f32; 2] {
    match season {
        SnowSeason::None => [0.0, quantise(f64::from(mean - amp - 5.0))],
        SnowSeason::Always => [0.0, quantise(f64::from(mean + amp + 5.0))],
        SnowSeason::Between { settle, gone } => {
            let length = (gone - settle).rem_euclid(1.0);
            let centre = settle + 0.5 * length;
            let coldest = (0.5 - theta / TAU).rem_euclid(1.0);
            let lag = (centre - coldest + 0.5).rem_euclid(1.0) - 0.5;
            let amp = amp.max(0.5);
            let limit = mean - amp * (std::f32::consts::PI * length).cos();
            [quantise(f64::from(lag)), quantise(f64::from(limit))]
        }
    }
}

/// The weather noise: the warped, zonally stretched pattern ([`noise::pattern`]) at each texel, ranked along each row
/// of latitude and mapped to a standard normal, so every row is exactly normal: a place sampling
/// a row at random offsets sees the climate's shares of cloud and rain (§5.2).
fn noise_pattern(seed: u32, w: usize, h: usize) -> Vec<f32> {
    let mut out = vec![0.0_f32; w * h];
    let band_rows = 1;
    let mut j0 = 0;
    while j0 < h {
        let j1 = (j0 + band_rows).min(h);
        let mut values: Vec<(f32, usize)> = (j0..j1)
            .flat_map(|j| (0..w).map(move |i| (j, i)))
            .map(|(j, i)| {
                (
                    noise::pattern(seed, noise::texel_dir(i, j, w, h)),
                    j * w + i,
                )
            })
            .collect();
        values.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let n = values.len() as f32;
        for (rank, (_, k)) in values.iter().enumerate() {
            out[*k] = quantise(f64::from(probit((rank as f32 + 0.5) / n)));
        }
        j0 = j1;
    }
    out
}

impl Baked {
    /// The share of the year gone at `tick` in a year of `year_ticks` (0 the northern spring).
    pub fn year_of(tick: f64, year_ticks: f64) -> f32 {
        (tick / year_ticks.max(1.0)).rem_euclid(1.0) as f32
    }

    /// The fixed fields as three RGBA float images on the static grid (rows from the north,
    /// columns from −180°), as the renderer uploads them: (annual mean °C, yearly harmonic re
    /// and im, ground height in tiles), (half-yearly harmonic re and im, moisture × lift,
    /// wetness), (snow lag, snow limit °C, weather noise, land share).
    pub fn static_texels(&self) -> [Vec<[f32; 4]>; 3] {
        let n = self.mean.len();
        let first = (0..n)
            .map(|k| {
                [
                    self.mean[k],
                    self.cycle[k][0],
                    self.cycle[k][1],
                    self.elevation[k].max(0.0),
                ]
            })
            .collect();
        let second = (0..n)
            .map(|k| {
                [
                    self.cycle2[k][0],
                    self.cycle2[k][1],
                    self.moisture[k] * self.lift[k],
                    self.wetness[k],
                ]
            })
            .collect();
        let third = (0..n)
            .map(|k| {
                [
                    self.snow_fit[k][0],
                    self.snow_fit[k][1],
                    self.pattern[k],
                    self.land[k],
                ]
            })
            .collect();
        [first, second, third]
    }

    /// Bytes the fields hold.
    pub fn bytes(&self) -> usize {
        let n = self.mean.len();
        // Eight one-value fields, three two-value fields, and the seasons.
        n * (4 * 8 + 3 * 4 * 2 + std::mem::size_of::<SnowSeason>())
    }

    /// A checksum of every field (FNV-1a over the bits), to compare two machines' bakes.
    pub fn checksum(&self) -> u64 {
        let mut h = 0xCBF2_9CE4_8422_2325_u64;
        let mut eat = |v: f32| {
            for b in v.to_bits().to_le_bytes() {
                h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01B3);
            }
        };
        for k in 0..self.mean.len() {
            eat(self.mean[k]);
            eat(self.cycle[k][0]);
            eat(self.cycle[k][1]);
            eat(self.cycle2[k][0]);
            eat(self.cycle2[k][1]);
            eat(self.moisture[k]);
            eat(self.lift[k]);
            eat(self.snow_fit[k][0]);
            eat(self.snow_fit[k][1]);
            eat(self.wetness[k]);
            eat(self.pattern[k]);
        }
        eat(self.zonal.swing);
        eat(self.zonal.lag);
        h
    }

    /// Continuous texel coordinates of a latitude (degrees) and longitude (radians).
    fn coords(&self, lat: f32, lon: f32) -> (f32, f32) {
        let x = (lon / TAU + 0.5) * self.width as f32 - 0.5;
        let y =
            ((90.0 - lat) / 180.0 * self.height as f32 - 0.5).clamp(0.0, (self.height - 1) as f32);
        (x, y)
    }

    /// A field at continuous texel coordinates, as the graphics card filters it.
    fn sample(&self, field: &[f32], x: f32, y: f32) -> f32 {
        let (x0, y0) = (x.floor(), y.floor());
        let (tx, ty) = (x - x0, y - y0);
        let w = self.width as i64;
        let i0 = (x0 as i64).rem_euclid(w) as usize;
        let i1 = (x0 as i64 + 1).rem_euclid(w) as usize;
        let j0 = y0 as usize;
        let j1 = (j0 + 1).min(self.height - 1);
        let row = |j: usize| {
            let a = field[j * self.width + i0];
            a + (field[j * self.width + i1] - a) * tx
        };
        row(j0) + (row(j1) - row(j0)) * ty
    }

    /// The fields at a place, filtered: (mean, re, im, re₂, im₂, height, moisture × lift, lag,
    /// limit, wetness).
    fn fields(&self, lat: f32, lon: f32) -> [f32; 10] {
        let (x, y) = self.coords(lat, lon);
        let s = |f: &dyn Fn(usize) -> f32| {
            let (x0, y0) = (x.floor(), y.floor());
            let (tx, ty) = (x - x0, y - y0);
            let w = self.width as i64;
            let i0 = (x0 as i64).rem_euclid(w) as usize;
            let i1 = (x0 as i64 + 1).rem_euclid(w) as usize;
            let j0 = y0 as usize;
            let j1 = (j0 + 1).min(self.height - 1);
            let row = |j: usize| {
                let a = f(j * self.width + i0);
                a + (f(j * self.width + i1) - a) * tx
            };
            row(j0) + (row(j1) - row(j0)) * ty
        };
        [
            s(&|k| self.mean[k]),
            s(&|k| self.cycle[k][0]),
            s(&|k| self.cycle[k][1]),
            s(&|k| self.cycle2[k][0]),
            s(&|k| self.cycle2[k][1]),
            s(&|k| self.elevation[k].max(0.0)),
            s(&|k| self.moisture[k] * self.lift[k]),
            s(&|k| self.snow_fit[k][0]),
            s(&|k| self.snow_fit[k][1]),
            s(&|k| self.wetness[k]),
        ]
    }

    /// The climate at the unit direction `dir` at the share of the year `year` (0 the northern
    /// spring), on ground `height` tiles above sea level (`None`: the texels' own height). With a
    /// height of its own, a pixel corrects the coarse temperature by the lapse rate (§6.2).
    pub fn climate(&self, dir: [f32; 3], height: Option<f32>, year: f32) -> State {
        let (lat, lon) = lat_lon(dir);
        self.climate_at(lat, lon, height, year)
    }

    /// [`Baked::climate`] at a latitude (degrees) and longitude (radians).
    pub fn climate_at(&self, lat: f32, lon: f32, height: Option<f32>, year: f32) -> State {
        let [mean, re, im, re2, im2, ground, wet, lag, limit, wetness] = self.fields(lat, lon);
        let height = height.unwrap_or(ground).max(0.0);
        // The yearly harmonic alone, for the snow's fitted season (§6.2).
        let at = |tau: f32| {
            let a = TAU * tau;
            mean + re * a.cos() - im * a.sin() - LAPSE * height
        };
        let a2 = 2.0 * TAU * year;
        let temperature = at(year) + re2 * a2.cos() - im2 * a2.sin();
        let rain_chance = (self.zonal.rain(lat, year) * wet).min(RAIN_MOST);
        let cloud_chance = (CLOUD_BASE + CLOUD_PER_RAIN * rain_chance).min(CLOUD_MOST);
        let storm_chance = rain_chance * STORM_SHARE * smoothstep(16.0, 28.0, temperature);
        let snow_lying = smoothstep(-SNOW_SOFT, SNOW_SOFT, limit - at(year - lag));
        // §6.3: dry climates bare, cold ones short-seasoned; green while warm and not in the
        // dry season.
        let arid = 1.0 - smoothstep(0.5, 1.0, wetness);
        let warmest = mean + re.hypot(im) - LAPSE * height;
        let mean_rain = (self.zonal_mean_rain(lat) * wet).max(1e-3);
        let green = smoothstep(0.3, 1.0, wetness)
            * smoothstep(0.0, 12.0, warmest)
            * smoothstep(2.0, 10.0, temperature)
            * (0.6 + 0.4 * smoothstep(0.25, 0.8, rain_chance / mean_rain))
            * (1.0 - snow_lying);
        State {
            temperature,
            rain_chance,
            cloud_chance,
            storm_chance,
            snow_lying,
            green,
            arid,
        }
    }

    /// How deep in its own winter the place at the unit direction `dir` is at the share of the
    /// year `year`, 0 to 1: 1 about its coldest moment, 0 for the warmer half of the year, in
    /// the tropics and where the year hardly changes the temperature. The two hemispheres keep
    /// opposite winters.
    pub fn winter(&self, dir: [f32; 3], year: f32) -> f32 {
        let (lat, lon) = lat_lon(dir);
        let (x, y) = self.coords(lat, lon);
        let re = self.sample_pair(&self.cycle, 0, x, y);
        let im = self.sample_pair(&self.cycle, 1, x, y);
        let amplitude = re.hypot(im);
        // T = mean + amplitude·cos(2πτ + θ): coldest where the cosine is −1.
        let cold = -(TAU * year + im.atan2(re)).cos();
        smoothstep(0.45, 0.85, cold)
            * smoothstep(WINTER_LAT.0, WINTER_LAT.1, lat.abs())
            * smoothstep(0.5 * WINTER_SWING, WINTER_SWING, amplitude)
    }

    /// One component of a two-value field at continuous texel coordinates.
    fn sample_pair(&self, field: &[[f32; 2]], c: usize, x: f32, y: f32) -> f32 {
        let (x0, y0) = (x.floor(), y.floor());
        let (tx, ty) = (x - x0, y - y0);
        let w = self.width as i64;
        let i0 = (x0 as i64).rem_euclid(w) as usize;
        let i1 = (x0 as i64 + 1).rem_euclid(w) as usize;
        let j0 = y0 as usize;
        let j1 = (j0 + 1).min(self.height - 1);
        let row = |j: usize| {
            let a = field[j * self.width + i0][c];
            a + (field[j * self.width + i1][c] - a) * tx
        };
        row(j0) + (row(j1) - row(j0)) * ty
    }

    /// The annual mean of the bands' chance of rain at latitude `lat`.
    fn zonal_mean_rain(&self, lat: f32) -> f32 {
        self.zonal.mean_rain(lat)
    }

    /// The two layers of weather noise at `tick` in a year of `year_ticks` (§5.2): each is
    /// carried by the band's wind for one cycle, faded in and out half a cycle apart. The
    /// renderer's per-frame pass reads them as uniforms.
    pub fn noise_layers(&self, tick: f64, year_ticks: f64) -> [NoiseLayer; 2] {
        let cycle = year_ticks / f64::from(CYCLES_PER_YEAR);
        [0_u32, 1].map(|layer| {
            let s = tick / cycle + 0.5 * f64::from(layer);
            let c = s.floor();
            let phase = (s - c) as f32;
            let id = (c as i64).rem_euclid(i64::from(CYCLES_PER_YEAR)) as i32;
            NoiseLayer {
                weight: 1.0 - (2.0 * phase - 1.0).abs(),
                phase,
                offset: TAU * noise::hash(self.seed ^ 0x5EA5_0115, [id, layer as i32, 1]),
                shift: noise::hash(self.seed ^ 0x0A11_CE55, [id, layer as i32, 2]),
            }
        })
    }

    /// The weather noise at a latitude (degrees) and longitude (radians) at `tick` in a year of
    /// `year_ticks` (§5): two layers carried by the band's wind, each for one cycle, faded in and
    /// out half a cycle apart and summed keeping a unit variance. Periodic in the year.
    pub fn noise_at(&self, lat: f32, lon: f32, tick: f64, year_ticks: f64) -> f32 {
        let (mut sum, mut weights) = (0.0, 0.0);
        for layer in self.noise_layers(tick, year_ticks) {
            let (at_lat, at_lon) = layer.source(lat, lon);
            let (x, y) = self.coords(at_lat, at_lon);
            sum += layer.weight * self.sample(&self.pattern, x, y);
            weights += layer.weight * layer.weight;
        }
        sum / weights.sqrt().max(1e-3)
    }

    /// The weather at the unit direction `dir` on ground `height` tiles high (`None`: the texels')
    /// at `tick` of the match, in a year of `year_ticks`: cloud where the noise passes the
    /// climate's threshold for cloud, rain or snow deeper in (snow where it is freezing),
    /// thunderstorms deeper still where it is hot (§5).
    pub fn sky(&self, dir: [f32; 3], height: Option<f32>, tick: f64, year_ticks: f64) -> Sky {
        self.sky_in(
            dir,
            height,
            Self::year_of(tick, year_ticks),
            tick,
            year_ticks,
        )
    }

    /// [`Baked::sky`] with the season held at the share of the year `year` while the weather
    /// still moves with `tick` (a setting that stops the seasons).
    pub fn sky_in(
        &self,
        dir: [f32; 3],
        height: Option<f32>,
        year: f32,
        tick: f64,
        year_ticks: f64,
    ) -> Sky {
        let (lat, lon) = lat_lon(dir);
        let state = self.climate_at(lat, lon, height, year);
        let z = self.noise_at(lat, lon, tick, year_ticks);
        let above = |chance: f32, soft: f32| {
            let at = probit(1.0 - chance);
            smoothstep(at - soft, at + soft, z)
        };
        let cloud = above(state.cloud_chance, CLOUD_SOFT);
        let precip = above(state.rain_chance, PRECIP_SOFT);
        let storm = above(state.storm_chance.max(1e-4), STORM_SOFT);
        let snow = snow_share(state.temperature);
        Sky {
            cloud,
            rain: precip * (1.0 - snow),
            snow: precip * snow,
            storm: storm * (1.0 - snow),
            noise: z,
        }
    }
}

#[cfg(test)]
mod tests;
