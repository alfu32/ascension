// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The climate of the planets drawn (task 222), on the CPU side: the geography a bake needs,
//! sampled from a planet's surface; the bakes themselves, each on a thread of its own so the
//! render thread never waits for one; the graphics settings; the season named in the HUD; and
//! which buildings wear winter lights. The model is `rom-climate` (`app/docs/climate-model.md`);
//! the GPU side is `scene/climate.rs`. Presentation only: nothing here reaches the simulation.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Instant;

use rom_climate::{Baked, Geography};

use crate::globe::{Globe, PlanetScene};
use crate::terrain::TileKind;

/// Graphics settings of the climate (task 222). The defaults draw every part of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClimateSettings {
    /// Draw the cloud layer and its shadows.
    pub clouds: bool,
    /// Let the seasons turn; off, the year stands still at [`ClimateSettings::fixed_season`].
    pub seasons: bool,
    /// The share of the year shown while the seasons stand still (0 the northern spring, 0.25
    /// its summer, 0.5 its autumn, 0.75 its winter).
    pub fixed_season: f32,
    /// Strings of small lights on some buildings in their local winter.
    pub winter_lights: bool,
}

impl Default for ClimateSettings {
    fn default() -> Self {
        Self {
            clouds: true,
            seasons: true,
            fixed_season: DEFAULT_FIXED_SEASON,
            winter_lights: true,
        }
    }
}

/// The season kept while the seasons stand still: the middle of the northern spring and of the
/// southern autumn, mild in both hemispheres.
pub const DEFAULT_FIXED_SEASON: f32 = 0.125;

impl ClimateSettings {
    /// These settings with the environment's overrides, for pictures and benches:
    /// `ROM_SEASON=<share of the year>` holds the season still there, `ROM_CLOUDS=0` and
    /// `ROM_WINTER_LIGHTS=0` turn those off.
    pub fn with_environment(self) -> Self {
        let read = |name: &str| std::env::var(name).ok().map(|v| v.trim().to_owned());
        environment_overrides(
            self,
            read("ROM_SEASON").as_deref(),
            read("ROM_CLOUDS").as_deref(),
            read("ROM_WINTER_LIGHTS").as_deref(),
        )
    }

    /// The share of the year drawn at the simulation time `tick` in a year of `year_ticks`.
    pub fn year_at(&self, tick: f64, year_ticks: f64) -> f32 {
        if self.seasons {
            Baked::year_of(tick, year_ticks)
        } else {
            self.fixed_season.rem_euclid(1.0)
        }
    }
}

/// [`ClimateSettings::with_environment`] with the variables' values given.
fn environment_overrides(
    mut settings: ClimateSettings,
    season: Option<&str>,
    clouds: Option<&str>,
    lights: Option<&str>,
) -> ClimateSettings {
    if let Some(share) = season
        .and_then(|v| v.parse::<f32>().ok())
        .filter(|v| v.is_finite())
    {
        settings.seasons = false;
        settings.fixed_season = share.rem_euclid(1.0);
    }
    let off = |v: Option<&str>| matches!(v, Some("0" | "off" | "false"));
    if off(clouds) {
        settings.clouds = false;
    }
    if off(lights) {
        settings.winter_lights = false;
    }
    settings
}

/// Columns of a planet's static climate grid (rows are half as many): about a texel a tile
/// round the equator, at most 512 (the climate is smooth at that scale; the ground's own height
/// sharpens the snow line per pixel).
pub fn grid_width(n: u32) -> usize {
    match 4 * n {
        c if c >= 384 => 512,
        c if c >= 192 => 256,
        _ => 128,
    }
}

/// Columns of the grid a body is baked on before its surface is known: a uniform planet,
/// zonal only, for the star-system view.
pub const UNIFORM_WIDTH: usize = 128;
/// The land share of a uniform planet (planets are about half land, `world-model.md`).
pub const UNIFORM_LAND: f32 = 0.5;

/// The geography of `globe` on a latitude-longitude grid `width` columns wide: each texel's
/// land share and ground height (tiles above sea level, 0 at sea), from four samples a texel.
pub fn geography_of(globe: &Globe, width: usize) -> Geography {
    let height = width / 2;
    let mut geography = Geography::uniform(width, height, 0.0, globe.radius());
    let kinds = globe.kinds();
    let surface = globe.surface();
    for j in 0..height {
        for i in 0..width {
            let (mut land, mut ground) = (0.0_f32, 0.0_f32);
            for (di, dj) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                let lon = ((i as f32 + di) / width as f32 - 0.5) * std::f32::consts::TAU;
                let colat = (j as f32 + dj) / height as f32 * std::f32::consts::PI;
                let dir = [
                    colat.sin() * lon.cos(),
                    colat.cos(),
                    colat.sin() * lon.sin(),
                ];
                let tile = globe.tile_of(dir);
                let kind = kinds
                    .get(surface.index(tile))
                    .copied()
                    .unwrap_or(TileKind::DeepSea);
                if is_land(kind) {
                    land += 0.25;
                    ground += 0.25 * globe.ground_height(dir);
                }
            }
            let k = j * width + i;
            geography.land[k] = land;
            geography.elevation[k] = if land > 0.0 { ground / land } else { 0.0 };
        }
    }
    geography
}

/// Whether a tile counts as land for the climate: everything but the sea and open space.
fn is_land(kind: TileKind) -> bool {
    !matches!(
        kind,
        TileKind::ShallowSea | TileKind::DeepSea | TileKind::Space
    )
}

/// What a body's climate was baked from: its surface (the scene taken up, held so its address
/// is never reused for another; none for a uniform planet) and the match's weather seed.
#[derive(Clone, Debug)]
struct BakeKey {
    surface: Option<Arc<PlanetScene>>,
    seed: u32,
}

impl PartialEq for BakeKey {
    fn eq(&self, other: &Self) -> bool {
        self.seed == other.seed
            && match (&self.surface, &other.surface) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            }
    }
}

/// One finished bake and how long it took.
struct Finished {
    key: BakeKey,
    baked: Arc<Baked>,
    millis: f64,
}

/// A body's climate as far as it is known.
#[derive(Default)]
struct BodyClimate {
    /// The newest finished bake.
    ready: Option<(BakeKey, Arc<Baked>)>,
    /// The bake under way, and what it is baked from.
    pending: Option<(BakeKey, Receiver<Finished>)>,
}

/// The climates of the bodies drawn, baked off the render thread: the loaded planet from its
/// surface (again after each repaint), any other habitable body as a uniform planet until its
/// surface is seen. A body keeps the last finished bake while the next is under way, so nothing
/// flickers.
#[derive(Default)]
pub(crate) struct ClimateStore {
    bodies: BTreeMap<u32, BodyClimate>,
    /// Bakes finished since the last [`ClimateStore::take_finished`]: body, bake, milliseconds.
    finished: Vec<(u32, Arc<Baked>, f64)>,
}

impl ClimateStore {
    /// Asks for the climate of the loaded planet `body`, whose surface is `globe` (the scene at
    /// `surface`), in the match with weather seed `seed`. Starts a bake when it is not baked
    /// from exactly these, or being baked.
    pub(crate) fn want_surface(
        &mut self,
        body: u32,
        surface: &Arc<PlanetScene>,
        globe: &Arc<Globe>,
        seed: u32,
    ) {
        let key = BakeKey {
            surface: Some(Arc::clone(surface)),
            seed,
        };
        let entry = self.bodies.entry(body).or_default();
        if entry.ready.as_ref().is_some_and(|(k, _)| *k == key)
            || entry.pending.as_ref().is_some_and(|(k, _)| *k == key)
        {
            return;
        }
        let globe = Arc::clone(globe);
        let width = grid_width(globe.n());
        let receiver = spawn_bake(key.clone(), move || geography_of(&globe, width), seed, body);
        entry.pending = Some((key, receiver));
    }

    /// Asks for the climate of the habitable body `body` seen from space: a uniform planet,
    /// unless a bake of its surface exists or is under way.
    pub(crate) fn want_uniform(&mut self, body: u32, seed: u32) {
        let entry = self.bodies.entry(body).or_default();
        let known = |k: &BakeKey| k.surface.is_some() || k.seed == seed;
        if entry.ready.as_ref().is_some_and(|(k, _)| known(k))
            || entry.pending.as_ref().is_some_and(|(k, _)| known(k))
        {
            return;
        }
        let key = BakeKey {
            surface: None,
            seed,
        };
        let make = || {
            Geography::uniform(
                UNIFORM_WIDTH,
                UNIFORM_WIDTH / 2,
                UNIFORM_LAND,
                crate::globe::planet_radius(64),
            )
        };
        let receiver = spawn_bake(key.clone(), make, seed, body);
        entry.pending = Some((key, receiver));
    }

    /// Takes up the bakes that have finished, without waiting for any.
    pub(crate) fn poll(&mut self) {
        for (body, entry) in &mut self.bodies {
            let Some((_, receiver)) = &entry.pending else {
                continue;
            };
            match receiver.try_recv() {
                Ok(done) => {
                    // A surface's bake outranks a uniform one finishing after it.
                    let older_surface = entry
                        .ready
                        .as_ref()
                        .is_some_and(|(k, _)| k.surface.is_some() && done.key.surface.is_none());
                    if !older_surface {
                        self.finished
                            .push((*body, Arc::clone(&done.baked), done.millis));
                        entry.ready = Some((done.key, done.baked));
                    }
                    entry.pending = None;
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    eprintln!("rom-render: the climate bake of body {body} stopped");
                    entry.pending = None;
                }
            }
        }
    }

    /// The bakes finished since the last call: body, bake and its time in milliseconds.
    pub(crate) fn take_finished(&mut self) -> Vec<(u32, Arc<Baked>, f64)> {
        std::mem::take(&mut self.finished)
    }

    /// The newest climate of `body`, if one is baked.
    pub(crate) fn get(&self, body: u32) -> Option<&Arc<Baked>> {
        self.bodies.get(&body)?.ready.as_ref().map(|(_, b)| b)
    }

    /// Whether `body`'s newest climate was baked from its surface.
    pub(crate) fn baked_from_surface(&self, body: u32) -> bool {
        self.bodies
            .get(&body)
            .and_then(|b| b.ready.as_ref())
            .is_some_and(|(k, _)| k.surface.is_some())
    }
}

/// Bakes on a thread of its own the geography `make` gives, for the weather seed `seed` and
/// body `body`; the result arrives on the returned channel.
fn spawn_bake(
    key: BakeKey,
    make: impl FnOnce() -> Geography + Send + 'static,
    seed: u32,
    body: u32,
) -> Receiver<Finished> {
    let (sender, receiver) = channel();
    let spawned = std::thread::Builder::new()
        .name("rom-climate-bake".into())
        .spawn(move || {
            let started = Instant::now();
            let geography = make();
            let baked = Arc::new(rom_climate::bake(&geography, seed, body));
            let _ = sender.send(Finished {
                key,
                baked,
                millis: started.elapsed().as_secs_f64() * 1e3,
            });
        });
    if let Err(error) = spawned {
        eprintln!("rom-render: could not start a climate bake: {error}");
    }
    receiver
}

/// The weather seed of a match: its seed folded to 32 bits.
pub fn weather_seed(match_seed: u64) -> u32 {
    (match_seed ^ (match_seed >> 32)) as u32
}

/// The season of the hemisphere at the unit direction `up` (+y north) at the share of the year
/// `year`, as the HUD names it by the clock: "Winter (north)". The quarters follow the year's
/// share for that hemisphere: spring from its equinox, summer from its solstice.
pub fn season_label(year: f32, up: [f32; 3]) -> String {
    let southern = up[1] < 0.0;
    let local = if southern {
        (year + 0.5).rem_euclid(1.0)
    } else {
        year.rem_euclid(1.0)
    };
    let name = ["Spring", "Summer", "Autumn", "Winter"][((local * 4.0) as usize).min(3)];
    let half = if southern { "south" } else { "north" };
    format!("{name} ({half})")
}

/// A share of buildings that wear winter lights: about a third of a city's, fewer of the
/// others (forts, barracks in the field), fewer still of the walls and gates.
pub fn lights_share(in_city: bool, line_piece: bool) -> f32 {
    if line_piece {
        0.06
    } else if in_city {
        0.35
    } else {
        0.14
    }
}

/// Whether the building `id` of the match with seed `seed` wears winter lights when its share
/// is `share`: the same answer for every player and every frame.
pub fn wears_lights(seed: u64, id: u32, share: f32) -> bool {
    rom_climate::noise::hash(weather_seed(seed) ^ 0x11C4_7E55, [id as i32, 7, 3]) < share
}

/// The warm colours of the winter lights: red, green, gold, blue and white.
pub const LIGHT_COLOURS: [[f32; 3]; 5] = [
    [1.0, 0.16, 0.12],
    [0.2, 1.0, 0.3],
    [1.0, 0.72, 0.18],
    [0.28, 0.45, 1.0],
    [1.0, 0.95, 0.85],
];

/// One winter light (task 222): a point of a string along a building's roof edges and eaves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WinterLight {
    /// Where it hangs, in the planet's frame (tiles, the centre at the origin).
    pub position: [f32; 3],
    /// Its colour, linear 0 to 1.
    pub colour: [f32; 3],
    /// Its own place in the flicker and the chase along its string, 0 to 1.
    pub phase: f32,
    /// How deep its building is in its local winter, 0 to 1.
    pub strength: f32,
    /// The building it hangs on (entity id).
    pub building: u32,
}

/// The climate of the planet drawn this frame, for a render extension (task 222): the baked
/// fields, the moment shown, and the GL textures the game draws it from, so an edition's
/// effects (rain, snow, storms, fog, sound) follow the same climate.
#[derive(Clone, Debug)]
pub struct ClimateFrame {
    /// The planet's universe id (0 without a universe).
    pub body: u32,
    /// Its baked climate: [`Baked::climate`] and [`Baked::sky`] evaluate it anywhere.
    pub baked: Arc<Baked>,
    /// Whether it was baked from the planet's surface (else a uniform planet, zonal only).
    pub from_surface: bool,
    /// The share of the year shown (the settings may hold it still).
    pub year: f32,
    /// The simulation time drawn, in ticks, which moves the weather.
    pub tick: f64,
    /// Ticks of the planet's year.
    pub year_ticks: f64,
    /// GL ids of the fixed fields ([`Baked::static_texels`]: units 5 to 7 while the climate
    /// pass draws).
    pub fields: [u32; 3],
    /// GL ids of this frame's climate state (`climateState`, `climateTone`; bound to texture
    /// units 8 and 9 while the world is drawn). See `assets/shaders/climate.fs`.
    pub state: [u32; 2],
    /// GL id of this frame's leaf state (task 228; `climateLeaf`, bound to texture unit 4 while
    /// the world is drawn): broadleaf crowns in leaf, the leaves' turn, the leaves on the ground
    /// and their age.
    pub leaf: u32,
    /// The cloud layer's radius, tiles (the planet's sea-level radius plus its height).
    pub cloud_radius: f32,
    /// The climate's graphics settings.
    pub settings: ClimateSettings,
}

impl ClimateFrame {
    /// The climate at the unit direction `dir` of the planet's frame on ground `height` tiles
    /// above sea level (`None`: the grid's own height), at the moment shown.
    pub fn climate(&self, dir: [f32; 3], height: Option<f32>) -> rom_climate::State {
        self.baked.climate(dir, height, self.year)
    }

    /// The weather there at the moment shown: cloud, rain, snow, storm.
    pub fn sky(&self, dir: [f32; 3], height: Option<f32>) -> rom_climate::Sky {
        self.baked
            .sky_in(dir, height, self.year, self.tick, self.year_ticks)
    }
}

impl PartialEq for ClimateFrame {
    fn eq(&self, other: &Self) -> bool {
        self.body == other.body
            && Arc::ptr_eq(&self.baked, &other.baked)
            && self.year == other.year
            && self.tick == other.tick
            && self.fields == other.fields
            && self.state == other.state
            && self.leaf == other.leaf
            && self.settings == other.settings
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_environment_holds_the_season_and_turns_parts_off() {
        let base = ClimateSettings::default();
        assert_eq!(environment_overrides(base, None, None, None), base);
        let held = environment_overrides(base, Some("0.8"), Some("0"), Some("off"));
        assert!(!held.seasons && !held.clouds && !held.winter_lights);
        assert!((held.year_at(1234.0, 72_000.0) - 0.8).abs() < 1e-6);
        let turning = environment_overrides(base, Some("x"), Some("1"), None);
        assert_eq!(turning, base);
        assert!((base.year_at(18_000.0, 72_000.0) - 0.25).abs() < 1e-6);
    }

    #[test]
    fn the_hud_names_opposite_seasons_in_the_two_halves() {
        assert_eq!(season_label(0.8, [0.0, 1.0, 0.0]), "Winter (north)");
        assert_eq!(season_label(0.8, [0.0, -1.0, 0.0]), "Summer (south)");
        assert_eq!(season_label(0.1, [0.3, 0.2, 0.9]), "Spring (north)");
        assert_eq!(season_label(0.6, [0.3, -0.2, 0.9]), "Spring (south)");
    }

    #[test]
    fn about_a_quarter_of_the_buildings_wear_lights_and_the_same_ones_each_time() {
        let city = (0..4000)
            .filter(|id| wears_lights(42, *id, lights_share(true, false)))
            .count();
        let field = (0..4000)
            .filter(|id| wears_lights(42, *id, lights_share(false, false)))
            .count();
        assert!((1100..1700).contains(&city), "city {city}");
        assert!(field < city / 2, "fewer outside the cities: {field}");
        let again = (0..4000)
            .filter(|id| wears_lights(42, *id, lights_share(true, false)))
            .count();
        assert_eq!(city, again);
        let other_match = (0..4000)
            .filter(|id| wears_lights(43, *id, lights_share(true, false)))
            .collect::<Vec<_>>();
        let this_match = (0..4000)
            .filter(|id| wears_lights(42, *id, lights_share(true, false)))
            .collect::<Vec<_>>();
        assert_ne!(this_match, other_match);
    }

    #[test]
    fn the_grid_follows_the_planet_size() {
        assert_eq!(grid_width(150), 512);
        assert_eq!(grid_width(60), 256);
        assert_eq!(grid_width(20), 128);
    }

    #[test]
    fn a_planet_surface_gives_its_land_and_heights() {
        let n = 24;
        let tiles = 6 * n as usize * n as usize;
        let kinds: Vec<TileKind> = (0..tiles)
            .map(|i| {
                if (i / (n as usize * n as usize)).is_multiple_of(2) {
                    TileKind::Land
                } else {
                    TileKind::DeepSea
                }
            })
            .collect();
        let scene = crate::globe::PlanetScene {
            n,
            kinds,
            heights: vec![180; tiles],
            feature_colors: Default::default(),
            starts: Vec::new(),
            nodes: Vec::new(),
            sun: Default::default(),
            sea_level: None,
        };
        let globe = Globe::new(&scene);
        let geography = geography_of(&globe, 64);
        let land = geography.land.iter().sum::<f32>() / geography.land.len() as f32;
        assert!((0.3..0.7).contains(&land), "half land: {land}");
        for (l, h) in geography.land.iter().zip(&geography.elevation) {
            assert!(*h >= 0.0);
            if *l == 0.0 {
                assert_eq!(*h, 0.0);
            }
        }
        assert_eq!(geography, geography_of(&globe, 64), "the same every time");
    }
}
