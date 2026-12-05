// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! How the rules say the world looks up close: `material`, `mesh`, `mesh_part` and
//! `entity_visual` rows turned into the plain [`SceneLooks`] the renderer takes, and the
//! [`ModelBook`] that picks each entity's composed model by its owner's faction and age.
//! Programs, generators and shapes are named by the rows; no definition key is looked at here
//! except the ones the rows themselves name.

use std::collections::BTreeMap;

use rom_mapgen::BaseTerrains;
use rom_models::book::material_look;
use rom_models::params::{Param, hex_colour, parse_params};
pub use rom_models::{COMPOSED, ModelEntry};
use rom_render::layers::{ShipScale, ShipScales};
use rom_render::{
    Generator, MaterialLook, ModelLook, ModelRef, ObjectLook, SceneLooks, SnowLook, TileKind,
    TileLook,
};
use rom_rules::{DefId, Rules};

/// The parameters of one row, with typed getters.
struct Params(BTreeMap<String, Param>);

impl Params {
    fn new(text: &str) -> Self {
        Self(parse_params(text))
    }

    fn number(&self, key: &str) -> Option<f32> {
        match self.0.get(key)? {
            Param::Number(n) => Some(*n as f32),
            Param::Text(_) => None,
        }
    }

    fn text(&self, key: &str) -> Option<&str> {
        match self.0.get(key)? {
            Param::Text(s) => Some(s),
            Param::Number(_) => None,
        }
    }

    fn colour(&self, key: &str) -> Option<[f32; 3]> {
        hex_colour(self.text(key)?)
    }

    fn count(&self, key: &str) -> Option<u32> {
        self.number(key)
            .filter(|n| n.is_finite() && *n >= 0.0)
            .map(|n| n.round() as u32)
    }
}

/// The material a row's parameter `key` names.
fn named_material(rules: &Rules, params: &Params, key: &str) -> Option<MaterialLook> {
    material_look(rules, rules.id_of(params.text(key)?)?)
}

/// The object look of the mesh `id` wearing `material`; `snow` covers its parts above the
/// mesh's `snow_line`.
fn object_look(
    rules: &Rules,
    id: DefId,
    material: MaterialLook,
    snow: Option<MaterialLook>,
) -> Option<ObjectLook> {
    let row = rules.meshes.get(&id)?;
    let generator = Generator::from_name(&row.generator)?;
    let params = Params::new(&row.params);
    let mut look = ObjectLook::new(generator, material);
    if let Some(v) = params.count("variants") {
        look.variants = v.clamp(1, 16);
    }
    if let Some(v) = params.count("count") {
        look.count = v.clamp(1, 32);
    }
    if let Some(v) = params.number("height").filter(|v| *v > 0.0) {
        look.height = v;
    }
    if let Some(v) = params.number("radius").filter(|v| *v > 0.0) {
        look.radius = v;
    }
    if let Some(v) = params.number("blade_width").filter(|v| *v > 0.0) {
        look.blade_width = v;
    }
    if let Some(v) = params.count("blades") {
        look.blades = v.clamp(1, 64);
    }
    if let Some(height) = params.number("trunk_height").filter(|v| *v > 0.0) {
        look.trunk = Some((
            height,
            params.colour("trunk_colour").unwrap_or([0.36, 0.26, 0.19]),
        ));
    }
    if let (Some(line), Some(material)) = (params.number("snow_line"), snow) {
        look.snow = Some(SnowLook { line, material });
    }
    Some(look)
}

/// How the tiles of terrain `id` look: its material, beach, and objects.
fn tile_look(rules: &Rules, terrain: DefId) -> Option<TileLook> {
    let material_id = rules.terrains.get(&terrain)?.material_id?;
    let row = rules.materials.get(&material_id)?;
    let params = Params::new(&row.params);
    let surface = material_look(rules, material_id);
    let object_material = named_material(rules, &params, "object_material").or(surface);
    let snow = named_material(rules, &params, "snow_material");
    let object = |key: &str| {
        let mesh = rules.id_of(params.text(key)?)?;
        object_look(rules, mesh, object_material?, snow)
    };
    let centre = object("objects");
    Some(TileLook {
        surface,
        shore: named_material(rules, &params, "shore_material"),
        centre,
        edge: object("edge_objects").or(centre),
    })
}

/// The tile kind the renderer gives terrain `id` (as the scene conversion does).
fn tile_kind(id: DefId, base: BaseTerrains) -> TileKind {
    if id == base.land {
        TileKind::Land
    } else if id == base.shallow {
        TileKind::ShallowSea
    } else if id == base.deep {
        TileKind::DeepSea
    } else if id == base.space {
        TileKind::Space
    } else {
        TileKind::Feature(u16::try_from(id.0).unwrap_or(u16::MAX))
    }
}

/// How large each ship type is drawn in the space views, from the `et_view_scale` rows, by
/// entity type (the `kind` of the renderer's entity and ship views). A starship keeps its
/// planet size when it lands (task 72); an orbital craft (`et_movement.climb_ticks`) comes
/// down into the air at its true size.
pub fn ship_scales(rules: &Rules) -> ShipScales {
    let mut scales: BTreeMap<u16, ShipScale> = rules
        .entity_types
        .iter()
        .filter_map(|(id, et)| {
            let row = et.view_scale.as_ref()?;
            let kind = u16::try_from(id.0).ok()?;
            let scale = ShipScale::from_pct(row.planet_pct, row.system_pct);
            let craft = et.movement.as_ref().is_some_and(|m| m.climb_ticks > 0);
            Some((
                kind,
                if craft {
                    scale.true_size_on_the_ground()
                } else {
                    scale
                },
            ))
        })
        .collect();
    // A building that lifted off (task 170b) is drawn in space at its true size, of the
    // smallest class: its floor and marker are the smallest ship's.
    let smallest = rules
        .entity_types
        .values()
        .filter_map(|et| et.view_scale.as_ref())
        .map(|row| row.system_pct)
        .min();
    if let Some(system_pct) = smallest {
        for (id, et) in &rules.entity_types {
            if et.class == rom_rules::EntityClass::Building
                && et.view_scale.is_none()
                && let Ok(kind) = u16::try_from(id.0)
            {
                scales.insert(kind, ShipScale::from_pct(100, system_pct));
            }
        }
    }
    ShipScales(scales)
}

/// Whether units of `et` sail: their movement class moves only on water (fluid terrains, and the
/// ground terrains whose material is water: rivers, task 205). A sea ship's `et_view_scale` row
/// sizes it on the planet only (task 208); it never goes to space.
#[cfg(test)]
pub(crate) fn sails(rules: &Rules, et: &rom_rules::EntityType) -> bool {
    let Some(movement) = et.movement.as_ref() else {
        return false;
    };
    let mut open = rules
        .movement_class_terrain
        .get(&movement.movement_class_id)
        .into_iter()
        .flatten()
        .filter(|r| r.speed_pct > 0)
        .peekable();
    open.peek().is_some()
        && open.all(|r| {
            rules.terrains.get(&r.terrain_id).is_some_and(|t| {
                t.layer == rom_rules::Layer::Fluid
                    || t.material_id
                        .and_then(|m| rules.materials.get(&m))
                        .is_some_and(|m| m.program == "water")
            })
        })
}

/// Everything the renderer needs to draw a planet or map of these rules up close, its baked
/// objects seeded by `seed`.
pub fn scene_looks(rules: &Rules, seed: u64, base: BaseTerrains) -> SceneLooks {
    let tiles = rules
        .terrains
        .keys()
        .filter_map(|&id| Some((tile_kind(id, base), tile_look(rules, id)?)))
        .collect();
    let mut buildings = BTreeMap::new();
    for (&kind, visuals) in &rules.entity_visuals {
        // The renderer draws one look per type: the row for every faction and age.
        // Review candidates are never drawn in a match.
        let mut playing = visuals.iter().filter(|v| v.candidate.is_none());
        let Some(visual) = playing
            .clone()
            .find(|v| v.faction_id.is_none() && v.age_id.is_none())
            .or_else(|| playing.next())
        else {
            continue;
        };
        let Some(material) = visual.material_id.and_then(|m| material_look(rules, m)) else {
            continue;
        };
        let Some(mut look) = object_look(rules, visual.mesh_id, material, None) else {
            continue;
        };
        // Only crop rows are laid out on a building's footprint so far.
        if look.generator != Generator::CropRows {
            continue;
        }
        look.height *= visual.scale_pct.max(1) as f32 / 100.0;
        if let Ok(kind) = u16::try_from(kind.0) {
            buildings.insert(kind, look);
        }
    }
    SceneLooks {
        seed,
        tiles,
        buildings,
        models: ModelBook::new(rules).looks(),
    }
}

/// Every composed model of the rules, in the order the renderer indexes them, and which one an
/// entity of a faction and age is drawn with.
#[derive(Clone, Debug, Default)]
pub struct ModelBook {
    /// The models, by index.
    pub entries: Vec<ModelEntry>,
    /// Model indices by entity type.
    by_type: BTreeMap<DefId, Vec<usize>>,
    /// Age ordinals.
    ordinals: BTreeMap<DefId, i64>,
    /// Each faction's parent.
    parents: BTreeMap<DefId, DefId>,
}

impl ModelBook {
    /// Reads the composed visuals of `rules` (entity types and visual rows in id order), their
    /// free-form parts from the model files built into the game.
    pub fn new(rules: &Rules) -> Self {
        Self::with_files(rules, crate::terrain::model_files())
    }

    /// As [`ModelBook::new`], with free-form parts from `files`.
    pub fn with_files(rules: &Rules, files: &rom_models::ModelFiles) -> Self {
        let mut book = Self {
            ordinals: rules.ages.iter().map(|(id, a)| (*id, a.ordinal)).collect(),
            parents: rules
                .factions
                .iter()
                .filter_map(|(id, f)| Some((*id, f.parent_id?)))
                .collect(),
            ..Self::default()
        };
        for entry in rom_models::composed_models(rules, files) {
            book.by_type
                .entry(entry.entity)
                .or_default()
                .push(book.entries.len());
            book.entries.push(entry);
        }
        book
    }

    /// The models as the renderer takes them, by index.
    pub fn looks(&self) -> Vec<ModelLook> {
        self.entries.iter().map(|e| e.look.clone()).collect()
    }

    /// The model an entity of type `entity` owned by a player of `faction` in `age` is drawn
    /// with: the most specific row (its own faction or the nearest ancestor's before a row
    /// for every faction, then the latest age not after `age`); review candidates never.
    pub fn resolve(&self, entity: DefId, faction: DefId, age: DefId) -> Option<ModelRef> {
        let now = self.ordinals.get(&age).copied().unwrap_or(i64::MAX);
        let mut chain = Vec::new();
        let mut current = Some(faction);
        while let Some(f) = current {
            if chain.contains(&f) {
                break;
            }
            chain.push(f);
            current = self.parents.get(&f).copied();
        }
        let rank = |entry: &ModelEntry| -> Option<(i64, i64)> {
            // A review candidate (task 73) is shown by the gallery only.
            if entry.candidate.is_some() {
                return None;
            }
            let faction_rank = match entry.faction {
                None => 0,
                Some(f) => 1_000 - chain.iter().position(|c| *c == f)? as i64,
            };
            let age_rank = match entry.age {
                None => -1,
                Some(a) => {
                    let ordinal = *self.ordinals.get(&a)?;
                    if ordinal > now {
                        return None;
                    }
                    ordinal
                }
            };
            Some((faction_rank, age_rank))
        };
        let mut best: Option<((i64, i64), usize)> = None;
        for &index in self.by_type.get(&entity)? {
            if let Some(key) = rank(&self.entries[index])
                && best.is_none_or(|(b, _)| key > b)
            {
                best = Some((key, index));
            }
        }
        let (_, index) = best?;
        let entry = &self.entries[index];
        Some(ModelRef {
            index: u16::try_from(index).ok()?,
            size: entry.size(),
            floor: entry.baked.bounds()[0][1].max(0.0) * entry.look.scale,
        })
    }

    /// As [`ModelBook::resolve`]; for a type with no look yet in `age`, its earliest look.
    pub fn resolve_any(&self, entity: DefId, faction: DefId, age: DefId) -> Option<ModelRef> {
        self.resolve(entity, faction, age).or_else(|| {
            let mut ages: Vec<(i64, DefId)> = self.ordinals.iter().map(|(a, o)| (*o, *a)).collect();
            ages.sort_unstable();
            ages.into_iter()
                .find_map(|(_, later)| self.resolve(entity, faction, later))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::load_rules;
    use rom_render::Program;
    use rom_rules::Layer;

    /// A review candidate (task 73) is in the book, so the gallery and its manifest show it,
    /// but no match draws it: whatever the faction and age, the approved look is resolved.
    /// The test offers its own candidate, as the seed has none open.
    #[test]
    fn review_candidates_are_never_drawn_in_a_match() {
        let extra = "INSERT INTO entity_visual(entity_type_id,faction_id,age_id,mesh_id,material_id,candidate) \
             SELECT (SELECT id FROM def WHERE key='bld.auto_lab'), NULL, (SELECT id FROM def WHERE key='age.fusion'), \
             (SELECT id FROM def WHERE key='mesh.library_ancient'), (SELECT id FROM def WHERE key='mat.mud_brick'), 'test';";
        let seed = format!("{}\n{extra}", crate::terrain::seed_with_models());
        let conn = rom_rules::build_rules_db(crate::terrain::SCHEMA, &seed).expect("rules db");
        let rules = Rules::load(&conn).expect("rules");
        let book = ModelBook::new(&rules);
        let candidates: Vec<&ModelEntry> = book
            .entries
            .iter()
            .filter(|e| e.candidate.is_some())
            .collect();
        assert!(!candidates.is_empty(), "the seed offers a candidate");
        for candidate in candidates {
            assert!(candidate.id.contains('~'), "{}", candidate.id);
            for faction in rules.factions.keys() {
                for age in rules.ages.keys() {
                    if let Some(m) = book.resolve(candidate.entity, *faction, *age) {
                        let drawn = &book.entries[usize::from(m.index)];
                        assert!(drawn.candidate.is_none(), "{} drawn", drawn.id);
                    }
                }
            }
        }
    }

    /// Task 164: the Galactic Federation has no looks of its own yet; everything in it is drawn
    /// as in the Age of Galactic War before it (the latest look at or before the age).
    #[test]
    fn the_federation_shows_the_galactic_war_looks() {
        let rules = load_rules().unwrap();
        let book = ModelBook::new(&rules);
        let id = |key: &str| rules.id_of(key).unwrap();
        let (war, federation) = (id("age.galactic"), id("age.federation"));
        let index = |m: Option<ModelRef>| m.map(|m| m.index);
        let battleship = book.resolve(id("unit.battleship"), id("race.human"), federation);
        assert_eq!(
            battleship.map(|m| book.entries[usize::from(m.index)].id.as_str()),
            Some("unit.battleship@galactic")
        );
        let mut drawn = 0;
        for faction in [
            "race.human",
            "race.avian",
            "race.reptilian",
            "nation.romans",
        ] {
            for entity in rules.entity_types.keys() {
                let then = book.resolve(*entity, id(faction), war);
                assert_eq!(
                    index(book.resolve(*entity, id(faction), federation)),
                    index(then),
                    "{} of {faction}",
                    rules.key(*entity)
                );
                drawn += usize::from(then.is_some());
            }
        }
        assert!(drawn > 100, "{drawn}");
    }

    #[test]
    fn looks_resolve_by_faction_then_age() {
        // A row of the avian race's own for the city, for every age.
        let extra = "INSERT INTO entity_visual(entity_type_id,faction_id,mesh_id,material_id) \
             SELECT (SELECT id FROM def WHERE key='bld.city'), (SELECT id FROM def WHERE key='race.avian'), \
             (SELECT id FROM def WHERE key='mesh.library_ancient'), (SELECT id FROM def WHERE key='mat.mud_brick');";
        let seed = format!("{}\n{extra}", crate::terrain::seed_with_models());
        let conn = rom_rules::build_rules_db(crate::terrain::SCHEMA, &seed).expect("rules db");
        let rules = Rules::load(&conn).expect("rules");
        let book = ModelBook::new(&rules);
        let id = |key: &str| rules.id_of(key).unwrap();
        let look = |entity: &str, faction: &str, age: &str| {
            book.resolve(id(entity), id(faction), id(age))
                .map(|m| book.entries[usize::from(m.index)].id.clone())
        };
        assert_eq!(
            look("bld.city", "nation.romans", "age.ancient").as_deref(),
            Some("bld.city@ancient")
        );
        assert_eq!(
            look("bld.city", "nation.romans", "age.classical").as_deref(),
            Some("bld.city@classical")
        );
        assert_eq!(
            look("bld.city", "nation.romans", "age.medieval").as_deref(),
            Some("bld.city@medieval")
        );
        // A later age without a look of its own keeps the latest one before it.
        assert_eq!(
            look("bld.city", "race.human", "age.galactic").as_deref(),
            Some("bld.city@automation")
        );
        // The race's own row wins over every age row, for the race and its nations.
        assert_eq!(
            look("bld.city", "race.avian", "age.classical").as_deref(),
            Some("bld.city@any+race.avian")
        );
        assert_eq!(
            look("bld.city", "nation.highwind", "age.ancient").as_deref(),
            Some("bld.city@any+race.avian")
        );
        assert_eq!(
            look("unit.citizen", "race.reptilian", "age.medieval").as_deref(),
            Some("unit.citizen@any")
        );
        assert_eq!(look("bld.temple", "race.human", "age.ancient"), None);
        // Sizes come from the baked model: the city covers most of its seven tiles.
        let city = book
            .resolve(id("bld.city"), id("race.human"), id("age.ancient"))
            .unwrap();
        assert!(
            city.size[0] > 6.0 && city.size[0] <= 7.0 && city.size[1] > 2.5,
            "{:?}",
            city.size
        );
    }

    #[test]
    fn unknown_shapes_and_knobs_are_skipped() {
        let extra = r##"INSERT INTO mesh_part(mesh_id,name,shape,params) VALUES
             ((SELECT id FROM def WHERE key='mesh.citizen'),'blob','blob','{}'),
             ((SELECT id FROM def WHERE key='mesh.citizen'),'odd','box','{"w":1,"wobble":3,"tint":"#ff0000"}');"##;
        let seed = format!("{}\n{extra}", crate::terrain::seed_with_models());
        let conn = rom_rules::build_rules_db(crate::terrain::SCHEMA, &seed).expect("rules db");
        let rules = Rules::load(&conn).expect("rules");
        let spec = rom_models::model_spec(
            &rules,
            crate::terrain::model_files(),
            rules.id_of("mesh.citizen").unwrap(),
            None,
            false,
        );
        assert!(spec.parts.iter().all(|p| p.name != "blob"));
        let odd = spec.parts.iter().find(|p| p.name == "odd").unwrap();
        assert_eq!(odd.knobs.get("w"), Some(&1.0));
        assert!(!odd.knobs.contains_key("wobble"));
        assert_eq!(odd.colours.get("tint"), Some(&[1.0, 0.0, 0.0]));
    }

    #[test]
    fn material_rows_cover_every_land_terrain() {
        let rules = load_rules().expect("rules");
        let mut programs = std::collections::BTreeSet::new();
        for terrain in rules.terrains.values() {
            if !matches!(terrain.layer, Layer::Ground | Layer::Fluid) {
                continue;
            }
            let key = rules.key(terrain.id);
            let material = terrain
                .material_id
                .unwrap_or_else(|| panic!("{key} has no material"));
            let look = material_look(&rules, material)
                .unwrap_or_else(|| panic!("{key}: the renderer has no program for its material"));
            programs.insert(look.program);
            // Water stays on the sea layer, everything else on the ground; a river (task 205) is
            // water on the ground no one builds on.
            if look.program == Program::Water {
                assert!(terrain.layer == Layer::Fluid || !terrain.buildable, "{key}");
            } else {
                assert_eq!(terrain.layer, Layer::Ground, "{key}");
            }
        }
        for wanted in [
            Program::Grass,
            Program::Stone,
            Program::Snow,
            Program::ForestFloor,
            Program::Water,
        ] {
            assert!(programs.contains(&wanted), "{wanted:?}");
        }
        // Sand comes in as the beach of a land terrain.
        let base = rom_mapgen::BaseTerrains {
            land: rules.id_of("ter.plain").unwrap(),
            shallow: rules.id_of("ter.coast").unwrap(),
            deep: rules.id_of("ter.deep").unwrap(),
            space: rules.id_of("ter.space").unwrap(),
        };
        let looks = scene_looks(&rules, 7, base);
        assert!(
            looks
                .tiles
                .iter()
                .any(|(_, t)| t.shore.is_some_and(|s| s.program == Program::Sand))
        );
        // Forests and mountains carry objects; the forest edge differs from its centre.
        let generators: Vec<(Option<Generator>, Option<Generator>)> = looks
            .tiles
            .iter()
            .map(|(_, t)| (t.centre.map(|o| o.generator), t.edge.map(|o| o.generator)))
            .collect();
        assert!(generators.contains(&(Some(Generator::ForestCentre), Some(Generator::ForestEdge))));
        assert!(generators.contains(&(Some(Generator::RockMassif), Some(Generator::RockMassif))));
        let massif = looks
            .tiles
            .iter()
            .find_map(|(_, t)| t.centre.filter(|o| o.generator == Generator::RockMassif))
            .unwrap();
        assert_eq!(massif.snow.map(|s| s.material.program), Some(Program::Snow));
        // Exactly the types with a crop-row visual are drawn as crops.
        assert!(!looks.buildings.is_empty());
        for (kind, look) in &looks.buildings {
            assert_eq!(look.generator, Generator::CropRows);
            assert_eq!(look.material.program, Program::Crop);
            assert!(rules.entity_visuals.contains_key(&DefId(u32::from(*kind))));
        }
        assert_eq!(looks.seed, 7);
    }

    #[test]
    fn ship_scales_per_view_come_from_the_rules() {
        let rules = load_rules().expect("rules");
        let scales = ship_scales(&rules);
        assert!(scales.0.len() >= 5, "{scales:?}");
        // A building (one that lifted off, task 170b) is of the smallest class at its true size.
        let smallest = scales
            .0
            .values()
            .map(|s| s.system)
            .fold(f32::INFINITY, f32::min);
        let ships: Vec<(&u16, &ShipScale)> = scales
            .0
            .iter()
            .filter(|(kind, scale)| {
                let et = &rules.entity_types[&DefId(u32::from(**kind))];
                if et.class != rom_rules::EntityClass::Building {
                    return true;
                }
                assert!(et.view_scale.is_none(), "{kind}");
                assert_eq!((scale.planet, scale.system), (1.0, smallest), "{kind}");
                false
            })
            .collect();
        assert!(ships.len() >= 5, "{ships:?}");
        for (kind, scale) in ships {
            let et = &rules.entity_types[&DefId(u32::from(*kind))];
            assert!(et.movement.is_some(), "{kind}");
            // Sea ships are sized on the planet only (task 208,
            // `every_sea_ship_has_its_size_on_the_planet`).
            if sails(&rules, et) {
                continue;
            }
            // Two to three times their true size above a planet (task 72: the starships as
            // large on the ground; orbital craft come down at their own size); in space a
            // class from a quarter to a half (task 96: the floor on screen and the marker).
            assert!((2.0..=3.2).contains(&scale.planet), "{kind}: {scale:?}");
            assert!((0.25..=0.5).contains(&scale.system), "{kind}: {scale:?}");
            let craft = et.movement.as_ref().is_some_and(|m| m.climb_ticks > 0);
            if et
                .movement
                .as_ref()
                .is_some_and(|m| m.landing_radius.is_some())
            {
                assert!((2.0..=3.0).contains(&scale.planet), "{kind}: {scale:?}");
            }
            assert_eq!(scale.landed, if craft { 1.0 } else { scale.planet });
        }
        // The sizes differ by ship class, and a type without a row keeps the default.
        let mut sizes: Vec<i64> = scales
            .0
            .iter()
            .filter(|(kind, _)| {
                let et = &rules.entity_types[&DefId(u32::from(**kind))];
                et.class != rom_rules::EntityClass::Building && !sails(&rules, et)
            })
            .map(|(_, s)| (s.planet * 100.0) as i64)
            .collect();
        sizes.sort_unstable();
        sizes.dedup();
        assert!(sizes.len() >= 3, "{sizes:?}");
        assert_eq!(scales.of(u16::MAX), ShipScale::default());
    }

    /// The ground a landed ship covers in the simulation (`et_movement.landing_radius`) is the
    /// hull the planet view draws: half its model's extent across or along at its planet scale.
    #[test]
    fn landing_radius_is_the_drawn_hull() {
        let rules = load_rules().expect("rules");
        let book = ModelBook::new(&rules);
        let scales = ship_scales(&rules);
        let mut checked = 0;
        for (id, et) in &rules.entity_types {
            let Some(radius) = et.movement.as_ref().and_then(|m| m.landing_radius) else {
                continue;
            };
            let entry = book
                .entries
                .iter()
                .find(|e| e.entity == *id)
                .unwrap_or_else(|| panic!("{id:?} has a landing radius and no model"));
            let size = entry.size();
            let scale = scales.of(u16::try_from(id.0).unwrap());
            let drawn = size[0].max(size[2]) / 2.0 * scale.landed * 1000.0;
            assert!(
                (radius as f32 - drawn).abs() <= drawn * 0.01 + 100.0,
                "{}: landing radius {radius}, drawn {drawn}",
                entry.id
            );
            checked += 1;
        }
        assert!(checked >= 3, "the ships that land have a landing radius");
    }

    /// Ships in space at their true size there (task 96, the model's own length at its planet
    /// scale, in the home planet's tiles) read as ships beside the bodies: every one shorter
    /// than the smallest moon is across, and the largest class longer than the smallest.
    #[test]
    fn ships_in_space_read_as_ships_beside_the_bodies() {
        use rom_render::layers::ship_true_length;
        use rom_render::universe::{HOME_PLANET_RADIUS, ROCK_RADIUS, ROCK_RADIUS_STEP};
        let rules = load_rules().expect("rules");
        let book = ModelBook::new(&rules);
        let scales = ship_scales(&rules);
        let per_tile = HOME_PLANET_RADIUS / rom_render::planet_radius(192);
        let moon = 2.0 * (ROCK_RADIUS + ROCK_RADIUS_STEP);
        let mut by_class: Vec<(f32, f32, String)> = Vec::new();
        for (&kind, &scale) in &scales.0 {
            let entity = DefId(u32::from(kind));
            // Sea ships never go to space.
            if sails(&rules, &rules.entity_types[&entity]) {
                continue;
            }
            for entry in book.entries.iter().filter(|e| e.entity == entity) {
                let model = rom_render::ModelRef {
                    index: 0,
                    size: entry.size(),
                    floor: 0.0,
                };
                let length = ship_true_length(Some(model), scale, per_tile);
                eprintln!(
                    "{:<40} class {:.2} length {length:6.1} units ({:.2} of a small moon)",
                    entry.id,
                    scales.class(kind),
                    length / moon
                );
                assert!(length < moon, "{}: {length} units", entry.id);
                by_class.push((scales.class(kind), length, entry.id.clone()));
            }
        }
        let largest = by_class.iter().map(|c| c.0).fold(1.0, f32::max);
        let mean = |class: f32| {
            let lengths: Vec<f32> = by_class
                .iter()
                .filter(|c| c.0 == class)
                .map(|c| c.1)
                .collect();
            lengths.iter().sum::<f32>() / lengths.len().max(1) as f32
        };
        assert!(mean(largest) > mean(1.0), "{by_class:?}");
    }

    /// The length of `entry`'s model bow to stern (its depth, `z`), in tiles at its own size.
    fn model_length(entry: &rom_models::book::ModelEntry) -> f32 {
        let [lo, hi] = entry.baked.bounds();
        (hi[2] - lo[2]) * entry.look.scale
    }

    /// The age part of a model id, `<entity key>@<age>[+<faction>]`.
    fn model_age(id: &str) -> &str {
        let age = id.split_once('@').map_or("", |(_, a)| a);
        age.split_once('+').map_or(age, |(a, _)| a)
    }

    /// Task 208: every sea ship has a size on the planet, by size class 1.5 to 4 times its own,
    /// never a class in space, and is drawn there through `ship_scales` at that size.
    #[test]
    fn every_sea_ship_has_its_size_on_the_planet() {
        let rules = load_rules().expect("rules");
        let scales = ship_scales(&rules);
        let ship_class = rules
            .movement_classes
            .iter()
            .find(|(_, c)| c.key == "ship")
            .map(|(id, _)| *id)
            .expect("movement class ship");
        let mut checked = 0;
        for (id, et) in &rules.entity_types {
            if et
                .movement
                .as_ref()
                .is_none_or(|m| m.movement_class_id != ship_class)
            {
                continue;
            }
            assert!(sails(&rules, et), "{id:?}");
            let row = et
                .view_scale
                .as_ref()
                .unwrap_or_else(|| panic!("{} has no et_view_scale row", rules.key(*id)));
            assert!((150..=400).contains(&row.planet_pct), "{row:?}");
            assert_eq!(row.system_pct, 100, "{row:?}");
            let scale = scales.of(u16::try_from(id.0).unwrap());
            assert_eq!(scale.landed, scale.planet);
            assert!((scale.planet - row.planet_pct as f32 / 100.0).abs() < 1e-6);
            checked += 1;
        }
        assert!(checked >= 15, "{checked} sea ships");
    }

    /// Task 208: a sea ship's collision radius grows with the hull the planet view draws (a
    /// fifth of its drawn length, up to 3 000 milli-tiles), so the generator's hull lengths are
    /// the models'.
    #[test]
    fn sea_ship_radius_follows_the_drawn_hull() {
        let rules = load_rules().expect("rules");
        let book = ModelBook::new(&rules);
        let mut checked = 0;
        for entry in &book.entries {
            let et = &rules.entity_types[&entry.entity];
            let Some(row) = et.view_scale.as_ref().filter(|_| sails(&rules, et)) else {
                continue;
            };
            let drawn = model_length(entry) * row.planet_pct as f32 / 100.0 * 1000.0;
            let expected = (drawn / 5.0).min(3000.0);
            assert!(
                (et.radius as f32 - expected).abs() <= 150.0,
                "{}: radius {}, drawn hull {drawn}",
                entry.id,
                et.radius
            );
            checked += 1;
        }
        assert!(checked >= 15, "{checked} sea ship models");
    }

    /// Task 208 (owner: "a landing ship that accommodates 20 or 30 units is as big as 2 tanks"):
    /// drawn on the planet, a sea transport is longer than what it carries, one carrying 20 or
    /// more longer than a row of six of the vehicles of its age (their tracks or wheels), and a
    /// dreadnought larger than a destroyer.
    #[test]
    fn sea_ships_are_drawn_larger_than_what_they_carry() {
        use rom_render::PartShape as Shape;
        let rules = load_rules().expect("rules");
        let book = ModelBook::new(&rules);
        let drawn = |entry: &rom_models::book::ModelEntry| {
            let et = &rules.entity_types[&entry.entity];
            let pct = et.view_scale.as_ref().map_or(100, |r| r.planet_pct);
            model_length(entry) * pct as f32 / 100.0
        };
        // The running gear of each tracked or wheeled vehicle: its length on the ground.
        let gear = |entry: &rom_models::book::ModelEntry| {
            let parts = entry
                .baked
                .parts
                .iter()
                .filter(|p| matches!(p.shape, Shape::Track | Shape::Wheel));
            let (lo, hi) = parts.fold((f32::MAX, f32::MIN), |(lo, hi), p| {
                (lo.min(p.bounds[0][2]), hi.max(p.bounds[1][2]))
            });
            (hi > lo).then_some((hi - lo) * entry.look.scale)
        };
        let mut rows = 0;
        for ship in &book.entries {
            let et = &rules.entity_types[&ship.entity];
            let Some(capacity) = et.container.as_ref().map(|c| c.capacity) else {
                continue;
            };
            if !sails(&rules, et) {
                continue;
            }
            let age = model_age(&ship.id);
            let length = drawn(ship);
            for cargo in book.entries.iter().filter(|e| model_age(&e.id) == age) {
                let ct = &rules.entity_types[&cargo.entity];
                if ct.class != rom_rules::EntityClass::Unit || sails(&rules, ct) {
                    continue;
                }
                if ct.movement.as_ref().is_some_and(|m| {
                    rules
                        .movement_classes
                        .get(&m.movement_class_id)
                        .is_some_and(|c| c.flies)
                }) {
                    continue;
                }
                assert!(
                    length > model_length(cargo),
                    "{} ({length}) beside {}",
                    ship.id,
                    cargo.id
                );
                if capacity >= 20
                    && let Some(vehicle) = gear(cargo)
                {
                    assert!(
                        length >= 6.0 * vehicle,
                        "{} ({length}) is shorter than six {} ({vehicle})",
                        ship.id,
                        cargo.id
                    );
                    rows += 1;
                }
            }
        }
        assert!(
            rows >= 2,
            "the large transports carry vehicles of their age"
        );
        let of = |id: &str| drawn(book.entries.iter().find(|e| e.id == id).unwrap());
        assert!(of("unit.dreadnought@modern") > of("unit.destroyer@modern"));
        assert!(of("unit.ship_of_the_line@enlightenment") > of("unit.frigate@enlightenment"));
    }
}
