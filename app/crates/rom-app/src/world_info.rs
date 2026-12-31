// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! What the render extension learns of the match (task 207): its seed, its terrains as the rules
//! define them, and which bodies have air. The same for every player of a match.

use rom_mapgen::BaseTerrains;
use rom_render::world_data::{BaseTerrainIds, TerrainInfo, WorldInfo};
use rom_rules::{BodyKind, Layer, Rules};

/// The world of the match with `seed` on `rules`, whose plain tiles are the terrains of `base`.
pub fn world_info(rules: &Rules, seed: u64, base: Option<BaseTerrains>) -> WorldInfo {
    let terrains = rules
        .terrains
        .values()
        .map(|terrain| {
            let mut tags: Vec<String> = rules
                .tags_by_def
                .get(&terrain.id)
                .into_iter()
                .flatten()
                .filter_map(|tag| rules.tags.get(tag).map(|t| t.key.clone()))
                .collect();
            tags.sort();
            TerrainInfo {
                id: terrain.id.0,
                key: rules.key(terrain.id).to_owned(),
                layer: layer_key(terrain.layer).to_owned(),
                tags,
            }
        })
        .collect();
    WorldInfo {
        seed,
        terrains,
        base: base.map_or_else(BaseTerrainIds::default, |b| BaseTerrainIds {
            land: Some(b.land.0),
            shallow_sea: Some(b.shallow.0),
            deep_sea: Some(b.deep.0),
            space: Some(b.space.0),
        }),
    }
}

/// The key of a movement layer, as the rules write it.
fn layer_key(layer: Layer) -> &'static str {
    match layer {
        Layer::Ground => "ground",
        Layer::Fluid => "fluid",
        Layer::Subfluid => "subfluid",
        Layer::Air => "air",
        Layer::Orbit => "orbit",
        Layer::Space => "space",
    }
}

/// Whether a body of `kind` has air. The rules have no column for it: a habitable planet (and a
/// body brought to life, which becomes one) and Empyrean (its surface and climate, task 232)
/// have air; a resource body (a moon, an asteroid), a star and the black hole have none.
pub fn has_air(kind: BodyKind) -> bool {
    matches!(kind, BodyKind::Habitable | BodyKind::Celestial)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules() -> Rules {
        crate::terrain::load_rules().expect("the rules load")
    }

    #[test]
    fn every_terrain_is_known_by_key_layer_and_tags() {
        let rules = rules();
        let world = world_info(&rules, 42, None);
        assert_eq!(world.seed, 42);
        assert_eq!(world.terrains.len(), rules.terrains.len());
        assert!(world.terrains.windows(2).all(|w| w[0].id < w[1].id));
        let desert = rules.id_of("ter.desert").expect("the rules have a desert");
        let info = world.terrain(desert.0).expect("the desert is known");
        assert_eq!(
            (info.key.as_str(), info.layer.as_str()),
            ("ter.desert", "ground")
        );
        let mountain = rules
            .id_of("ter.mountain")
            .expect("the rules have mountains");
        assert!(
            world
                .terrain(mountain.0)
                .is_some_and(|t| t.has_tag("no_landing")),
            "tags come from the rules"
        );
        let feature = rom_render::TileKind::Feature(desert.0 as u16);
        assert_eq!(
            world.terrain_of(feature).map(|t| t.key.as_str()),
            Some("ter.desert")
        );
    }

    #[test]
    fn the_seed_and_the_wind_are_the_same_for_two_players_of_one_match() {
        use rom_render::world_data::Wind;
        // The server's setup, which every player builds the match from (`net::session::begin`):
        // the seed comes from it, whatever each player's own `--seed`.
        let setup = rom_net::MatchSetup {
            seed: 77,
            style: None,
            factions: vec![],
            map: rom_net::MapSpec::Sphere { n: 16 },
            home_size: None,
            start_placement: None,
            city_area: None,
            gather_rate: 100,
            research_time: 100,
            curfew: String::new(),
            cooperative_building: false,
            teams: vec![],
            fixed_teams: false,
            drop_in: false,
            open_world: false,
            age: None,
            script: String::new(),
            ai: vec![],
            humans: vec![1, 2],
            elimination: None,
        };
        let rules = rules();
        let player = |_: u32| {
            let settings = setup.to_settings().expect("valid setup");
            world_info(&rules, settings.content.seed, None)
        };
        let (one, two) = (player(1), player(2));
        assert_eq!(one, two);
        assert_eq!(one.seed, 77);
        for tick in [0.0, 1_234.5, 98_765.0] {
            assert_eq!(Wind::at(one.seed, tick), Wind::at(two.seed, tick));
        }
    }

    #[test]
    fn an_airless_moon_says_so() {
        assert!(has_air(BodyKind::Habitable) && has_air(BodyKind::Celestial));
        for kind in [BodyKind::Resource, BodyKind::Star, BodyKind::BlackHole] {
            assert!(!has_air(kind), "{kind:?}");
        }
    }
}
