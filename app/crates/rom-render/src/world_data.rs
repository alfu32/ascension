// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! What the render extension learns of the world beyond the picture (task 207): the match's
//! seed and terrains ([`WorldInfo`]), a coarse sample of the ground around the point looked at
//! ([`BiomeSample`]), the wind ([`Wind`]) and the season ([`Season`]), the bodies drawn in space
//! ([`BodyInView`]) and the unit under direct control ([`ControlledUnit`]).
//!
//! All of it is presentation: the wind and the season follow the match's seed and the tick
//! alone, so every player of one match sees the same weather, and none of it reaches the
//! simulation. `app/docs/hd-seams.md` describes it for an edition.

use crate::direct::DriveView;
use crate::globe::Globe;
use crate::orbit::tangent_frame;
use crate::terrain::TileKind;
use crate::universe::BodyViewKind;

/// What the rules say of one terrain: its definition id, key, movement layer and tags.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TerrainInfo {
    /// Its definition id in the rules (`rom_rules::DefId`); a feature tile's
    /// [`TileKind::Feature`] carries it.
    pub id: u32,
    /// Its key (`ter.desert`).
    pub key: String,
    /// The movement layer it belongs to (`ground`, `fluid`, `space`).
    pub layer: String,
    /// The keys of its tags, ascending.
    pub tags: Vec<String>,
}

impl TerrainInfo {
    /// Whether it carries the tag `tag`.
    pub fn has_tag(&self, tag: &str) -> bool {
        self.tags.iter().any(|t| t == tag)
    }
}

/// The terrains behind the plain tile kinds: land, shallow and deep sea, and space.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BaseTerrainIds {
    /// The terrain of [`TileKind::Land`].
    pub land: Option<u32>,
    /// The terrain of [`TileKind::ShallowSea`].
    pub shallow_sea: Option<u32>,
    /// The terrain of [`TileKind::DeepSea`].
    pub deep_sea: Option<u32>,
    /// The terrain of [`TileKind::Space`].
    pub space: Option<u32>,
}

/// The match as the render extension sees it, published when the match is shown: the same for
/// every player of the match.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorldInfo {
    /// The match's seed (the map seed every player's match was built from).
    pub seed: u64,
    /// Every terrain of the rules, ascending by id.
    pub terrains: Vec<TerrainInfo>,
    /// The terrains of the plain tile kinds.
    pub base: BaseTerrainIds,
}

impl WorldInfo {
    /// The terrain with definition id `id`.
    pub fn terrain(&self, id: u32) -> Option<&TerrainInfo> {
        self.terrains
            .binary_search_by_key(&id, |t| t.id)
            .ok()
            .map(|i| &self.terrains[i])
    }

    /// The terrain a tile of `kind` is.
    pub fn terrain_of(&self, kind: TileKind) -> Option<&TerrainInfo> {
        let id = match kind {
            TileKind::Land => self.base.land?,
            TileKind::ShallowSea => self.base.shallow_sea?,
            TileKind::DeepSea => self.base.deep_sea?,
            TileKind::Space => self.base.space?,
            TileKind::Feature(id) => u32::from(id),
        };
        self.terrain(id)
    }

    /// The terrain most cells of `sample` are (the lowest id among equals); `None` when no cell
    /// has a known terrain.
    pub fn dominant(&self, sample: &BiomeSample) -> Option<&TerrainInfo> {
        let mut counts: Vec<(u32, usize)> = Vec::with_capacity(BIOME_SIDE * BIOME_SIDE);
        for cell in sample.cells.iter().flatten() {
            if let Some(terrain) = self.terrain_of(cell.kind) {
                match counts.iter_mut().find(|(id, _)| *id == terrain.id) {
                    Some((_, n)) => *n += 1,
                    None => counts.push((terrain.id, 1)),
                }
            }
        }
        let (id, _) = counts
            .into_iter()
            .max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0)))?;
        self.terrain(id)
    }
}

/// Cells along each side of a [`BiomeSample`].
pub const BIOME_SIDE: usize = 5;
/// Tiles between two cells of a [`BiomeSample`].
pub const BIOME_SPACING: f32 = 4.0;

/// One cell of a [`BiomeSample`]: the tile there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BiomeCell {
    /// Its tile kind ([`WorldInfo::terrain_of`] gives its terrain).
    pub kind: TileKind,
    /// Height of its ground (or of the sea surface) above sea level, tiles.
    pub height: f32,
}

/// A coarse sample of the ground around the point looked at: [`BIOME_SIDE`] by [`BIOME_SIDE`]
/// tiles, [`BIOME_SPACING`] tiles apart, the point looked at in the middle. Rows run from north
/// to south and columns from west to east, along the planet's surface (across face edges).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BiomeSample {
    /// Tiles between two cells.
    pub spacing: f32,
    /// The cells, `cells[row][column]`; the point looked at is `cells[2][2]`.
    pub cells: [[BiomeCell; BIOME_SIDE]; BIOME_SIDE],
}

impl BiomeSample {
    /// The sample on `globe` around the surface point under `target` (planet frame, tiles).
    pub(crate) fn of(globe: &Globe, target: [f32; 3]) -> Option<BiomeSample> {
        let length = (target[0] * target[0] + target[1] * target[1] + target[2] * target[2]).sqrt();
        if length < 1e-3 {
            return None;
        }
        let dir = target.map(|c| c / length);
        let (north, east) = tangent_frame(dir);
        let radius = globe.radius().max(1.0);
        let middle = (BIOME_SIDE / 2) as f32;
        let kinds = globe.kinds();
        let surface = globe.surface();
        let mut cells = [[BiomeCell {
            kind: TileKind::Land,
            height: 0.0,
        }; BIOME_SIDE]; BIOME_SIDE];
        for (row, line) in cells.iter_mut().enumerate() {
            for (column, cell) in line.iter_mut().enumerate() {
                let up = (middle - row as f32) * BIOME_SPACING / radius;
                let right = (column as f32 - middle) * BIOME_SPACING / radius;
                let point: [f32; 3] =
                    std::array::from_fn(|i| (dir[i] + north[i] * up + east[i] * right) * radius);
                let tile = globe.tile_of(point);
                *cell = BiomeCell {
                    kind: *kinds.get(surface.index(tile))?,
                    height: globe.ground_height(point),
                };
            }
        }
        Some(BiomeSample {
            spacing: BIOME_SPACING,
            cells,
        })
    }

    /// The cell at the point looked at.
    pub fn centre(&self) -> BiomeCell {
        self.cells[BIOME_SIDE / 2][BIOME_SIDE / 2]
    }

    /// The share of the cells (0 to 1) whose kind passes `test`.
    pub fn share(&self, test: impl Fn(TileKind) -> bool) -> f32 {
        let hits = self.cells.iter().flatten().filter(|c| test(c.kind)).count();
        hits as f32 / (BIOME_SIDE * BIOME_SIDE) as f32
    }

    /// How far the cells' heights spread: the highest minus the lowest, tiles.
    pub fn relief(&self) -> f32 {
        let heights = self.cells.iter().flatten().map(|c| c.height);
        let (low, high) = heights.fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(v), h.max(v)));
        (high - low).max(0.0)
    }

    /// How far the point looked at lies below the mean of the cells around it, tiles: positive
    /// in a valley, negative on a ridge.
    pub fn hollow(&self) -> f32 {
        let around: f32 =
            self.cells.iter().flatten().map(|c| c.height).sum::<f32>() - self.centre().height;
        around / (BIOME_SIDE * BIOME_SIDE - 1) as f32 - self.centre().height
    }
}

/// Ticks of one spell of wind: the wind turns from one spell's to the next across it.
pub const WIND_SPELL_TICKS: f64 = 2_400.0;
/// Ticks of one gust: the strength wavers this fast within a spell.
pub const WIND_GUST_TICKS: f64 = 160.0;

/// The wind over the planet: a direction and a strength that follow the match's seed and the
/// tick only, so every player of a match feels the same wind. Presentation only.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wind {
    /// The way it blows toward, degrees clockwise from north (0 north, 90 east).
    pub bearing_deg: f32,
    /// Its strength, 0 calm to 1 a gale, gusts included.
    pub strength: f32,
}

impl Default for Wind {
    fn default() -> Self {
        Self::at(0, 0.0)
    }
}

/// A number from `seed` and `n` spread over the whole range of `u64` (SplitMix64).
fn mix(seed: u64, n: u64) -> u64 {
    let mut z = seed ^ n.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    z = z.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// The share `n` of `u64` stands for, 0 to 1.
fn unit(n: u64) -> f64 {
    (n >> 11) as f64 / (1_u64 << 53) as f64
}

fn smooth(t: f64) -> f64 {
    t * t * (3.0 - 2.0 * t)
}

impl Wind {
    /// The wind of the match with `seed` at the simulation time `tick` (fractional between two
    /// ticks): only additions, products and comparisons, so it comes out the same on every
    /// machine.
    pub fn at(seed: u64, tick: f64) -> Wind {
        let tick = tick.max(0.0);
        let spell = tick / WIND_SPELL_TICKS;
        let index = spell.floor();
        let t = smooth(spell - index);
        let index = index as u64;
        let bearing = |k: u64| unit(mix(seed, 2 * k)) * 360.0;
        // Most spells a breeze, a few a gale.
        let strength = |k: u64| {
            let s = unit(mix(seed, 2 * k + 1));
            0.1 + 0.75 * s * s
        };
        let (from, to) = (bearing(index), bearing(index + 1));
        let mut turn = to - from;
        if turn > 180.0 {
            turn -= 360.0;
        } else if turn < -180.0 {
            turn += 360.0;
        }
        let bearing = (from + turn * t).rem_euclid(360.0);
        let base = strength(index) + (strength(index + 1) - strength(index)) * t;
        let gust_at = tick / WIND_GUST_TICKS;
        let gust_index = gust_at.floor();
        let g = smooth(gust_at - gust_index);
        let gust_index = gust_index as u64;
        let gust = |k: u64| unit(mix(seed ^ 0x5bd1_e995, k)) - 0.5;
        let gust = gust(gust_index) + (gust(gust_index + 1) - gust(gust_index)) * g;
        Wind {
            bearing_deg: bearing as f32,
            strength: (base * (1.0 + 0.5 * gust)).clamp(0.0, 1.0) as f32,
        }
    }

    /// The wind's direction along the ground at the point whose outward direction from the
    /// planet's centre is `up` (planet frame), as a unit vector.
    pub fn along(&self, up: [f32; 3]) -> [f32; 3] {
        let (north, east) = tangent_frame(up);
        let (sin, cos) = self.bearing_deg.to_radians().sin_cos();
        std::array::from_fn(|i| north[i] * cos + east[i] * sin)
    }
}

/// Days of the light in one year of the seasons' slow cycle.
pub const YEAR_DAYS: u64 = 12;

/// The season: the world model has no year (the planet's axis has no tilt by default), so the
/// seasons are a deterministic slow cycle of [`YEAR_DAYS`] days of the light, from the northern
/// spring at tick 0. Presentation only.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Season {
    /// The share of the year gone, 0 to 1: 0 the northern spring, 0.25 its summer, 0.5 its
    /// autumn, 0.75 its winter.
    pub year: f32,
    /// The same for the hemisphere of the point looked at: half a year apart in the south.
    pub local: f32,
    /// Whether the point looked at is in the southern hemisphere.
    pub southern: bool,
}

impl Default for Season {
    fn default() -> Self {
        Self::at(0.0, 0, [0.0, 1.0, 0.0])
    }
}

impl Season {
    /// The season at the simulation time `tick` on a planet whose day lasts `day_ticks` (0 takes
    /// the default day), at the point whose outward direction is `up` (planet frame; +y north).
    pub fn at(tick: f64, day_ticks: u64, up: [f32; 3]) -> Season {
        let day = if day_ticks == 0 {
            crate::sun::DEFAULT_DAY_TICKS
        } else {
            day_ticks
        };
        let year_ticks = (day * YEAR_DAYS) as f64;
        let year = (tick.max(0.0) / year_ticks).fract();
        let southern = up[1] < 0.0;
        let local = if southern { (year + 0.5).fract() } else { year };
        Season {
            year: year as f32,
            local: local as f32,
            southern,
        }
    }
}

/// A body drawn in space (the star-system view), or the loaded planet drawn as its own globe:
/// given to [`crate::RenderExtension::body_in_space`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BodyInView {
    /// Its universe id; 0 for the planet of a match without a universe.
    pub id: u32,
    /// A habitable planet, a resource body (a moon, a rock) or the celestial planet.
    pub kind: BodyViewKind,
    /// Whether it has air (from its body kind: habitable planets have).
    pub air: bool,
    /// Its centre in the frame drawn: the system frame in the star-system view, the origin for
    /// the loaded globe.
    pub centre: [f32; 3],
    /// Its radius as drawn, in the units of that frame (tiles for the loaded globe).
    pub radius: f32,
    /// Its axes in that frame: the planet's own x, y (north) and z. In the star-system view the
    /// loaded planet turns with the day; other bodies, and the globe in its own frame, keep the
    /// identity.
    pub rotation: [[f32; 3]; 3],
    /// Unit vector from its centre toward the light of its star.
    pub toward_star: [f32; 3],
    /// How far the system's detail has faded in, 0 to 1 (1 for the loaded globe).
    pub opacity: f32,
    /// Whether this is the loaded planet drawn as its own globe, in its own frame.
    pub globe: bool,
}

/// The unit under direct control (task 200), as drawn this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ControlledUnit {
    /// Its entity id.
    pub entity: u32,
    /// Its entity type: its definition id in the rules.
    pub type_id: u32,
    /// How the camera sits for it.
    pub view: DriveView,
    /// Where it is: in the planet's frame (tiles) on a planet, in the system frame for a ship in
    /// space ([`DriveView::Space`]).
    pub position: [f32; 3],
    /// Unit vector of its heading in that frame.
    pub heading: [f32; 3],
    /// How fast it moves, in the units of that frame a game second.
    pub speed: f32,
    /// Ticks since it last fired (simulation time drawn); `None` if not seen to fire.
    pub since_fired: Option<f64>,
    /// Ticks since it was last hit (its hit points fell); `None` if not seen hit.
    pub since_hit: Option<f64>,
    /// Whether the steering camera draws this frame (it is placed at the unit).
    pub camera: bool,
    /// Whether that camera is the pilot's view of an aircraft or a spaceship (task 211): the eye
    /// at the pilot's seat, the unit itself not drawn, a cockpit frame over the picture
    /// ([`crate::RenderExtension::cockpit`]).
    pub pilot: bool,
    /// An aircraft's state against the ground (task 230); `None` for any other unit.
    pub flight: Option<crate::direct::FlightPhase>,
    /// An aircraft's height above the ground below it, in tiles (task 230); 0 for any other
    /// unit and while landed.
    pub height: f32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::globe::PlanetScene;
    use rom_geo::{SurfacePos, Tile};
    use std::collections::BTreeMap;

    const DESERT: u16 = 41;

    fn world(seed: u64) -> WorldInfo {
        let terrain = |id: u32, key: &str, layer: &str| TerrainInfo {
            id,
            key: key.into(),
            layer: layer.into(),
            tags: Vec::new(),
        };
        WorldInfo {
            seed,
            terrains: vec![
                terrain(3, "ter.plain", "ground"),
                terrain(4, "ter.coast", "fluid"),
                terrain(u32::from(DESERT), "ter.desert", "ground"),
            ],
            base: BaseTerrainIds {
                land: Some(3),
                shallow_sea: Some(4),
                ..BaseTerrainIds::default()
            },
        }
    }

    /// A planet of plain land with a desert of `reach` tiles about tile (24, 24), the middle of
    /// face 0, so the sample stays on one face.
    fn desert_planet(n: u32, reach: i32) -> PlanetScene {
        let tiles = 6 * (n * n) as usize;
        let mut kinds = vec![TileKind::Land; tiles];
        for y in 0..n as i32 {
            for x in 0..n as i32 {
                if (x - 24).abs() <= reach && (y - 24).abs() <= reach {
                    kinds[(y * n as i32 + x) as usize] = TileKind::Feature(DESERT);
                }
            }
        }
        PlanetScene {
            n,
            kinds,
            heights: vec![128; tiles],
            feature_colors: BTreeMap::from([(DESERT, [220, 190, 120])]),
            starts: Vec::new(),
            nodes: Vec::new(),
            sun: Default::default(),
            sea_level: None,
        }
    }

    #[test]
    fn the_biome_sample_around_a_desert_tile_says_desert() {
        let globe = Globe::new(&desert_planet(48, 12));
        let at = globe.dir_of(SurfacePos::from(Tile {
            face: 0,
            x: 24,
            y: 24,
        }));
        let target = at.map(|c| c * globe.radius());
        let sample = BiomeSample::of(&globe, target).expect("a sample on the surface");
        let world = world(7);
        assert_eq!(sample.centre().kind, TileKind::Feature(DESERT));
        assert_eq!(
            world
                .terrain_of(sample.centre().kind)
                .map(|t| t.key.as_str()),
            Some("ter.desert")
        );
        assert_eq!(
            world.dominant(&sample).map(|t| t.key.as_str()),
            Some("ter.desert")
        );
        assert_eq!(sample.share(|k| k == TileKind::Feature(DESERT)), 1.0);
        assert!(sample.relief() < 0.5, "level ground: {}", sample.relief());
        // A small desert in a plain: the point looked at is desert, the land around it plain.
        let globe = Globe::new(&desert_planet(48, 1));
        let sample = BiomeSample::of(&globe, target).expect("a sample on the surface");
        assert_eq!(sample.centre().kind, TileKind::Feature(DESERT));
        assert_eq!(
            world.dominant(&sample).map(|t| t.key.as_str()),
            Some("ter.plain")
        );
        assert_eq!(
            world.terrain_of(TileKind::DeepSea),
            None,
            "no deep sea known"
        );
    }

    #[test]
    fn the_wind_follows_the_seed_and_the_tick_only() {
        // Two players of one match: the same seed and tick give the same wind.
        let (one, two) = (world(1234), world(1234));
        for tick in [0.0, 17.5, 2_399.0, 2_400.0, 50_000.25] {
            assert_eq!(Wind::at(one.seed, tick), Wind::at(two.seed, tick));
        }
        let changes = (0..40)
            .filter(|k| Wind::at(1234, *k as f64 * 2_400.0) != Wind::at(99, *k as f64 * 2_400.0))
            .count();
        assert!(changes > 30, "another match, another wind");
        // It turns smoothly: never more than a few degrees a second.
        let mut last = Wind::at(5, 0.0);
        for tick in 1..10_000 {
            let now = Wind::at(5, f64::from(tick) * 2.0);
            let mut turn = (now.bearing_deg - last.bearing_deg).abs();
            turn = turn.min(360.0 - turn);
            assert!(turn < 2.0, "tick {tick}: turned {turn}°");
            assert!((0.0..=1.0).contains(&now.strength));
            last = now;
        }
        let east = Wind {
            bearing_deg: 90.0,
            strength: 0.5,
        }
        .along([0.0, 0.0, 1.0]);
        let (_, expected) = tangent_frame([0.0, 0.0, 1.0]);
        assert!((0..3).all(|i| (east[i] - expected[i]).abs() < 1e-5));
    }

    #[test]
    fn the_seasons_turn_once_a_year_and_differ_by_hemisphere() {
        let day = 6_000;
        let year = (day * YEAR_DAYS) as f64;
        let north = Season::at(year * 0.25, day, [0.0, 1.0, 0.0]);
        let south = Season::at(year * 0.25, day, [0.0, -1.0, 0.0]);
        assert!((north.year - 0.25).abs() < 1e-6 && (north.local - 0.25).abs() < 1e-6);
        assert!(south.southern && (south.local - 0.75).abs() < 1e-6);
        assert_eq!(Season::at(year * 1.25, day, [0.0, 1.0, 0.0]), north);
        assert_eq!(Season::at(0.0, 0, [0.0, 1.0, 0.0]).year, 0.0);
    }
}
