// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! A save is refused when it does not belong to the rules, or is damaged.

mod common;

use common::*;
use rom_save::SaveError;
use rom_sim::World;

fn small() -> (std::sync::Arc<rom_rules::Rules>, World) {
    let rules = rules();
    let mut w = World::battle_scenario(rules.clone(), 3, 4).unwrap();
    ticks(&mut w, 10);
    (rules, w)
}

#[test]
fn a_save_from_other_rules_is_refused() {
    let (rules, w) = small();
    let path = temp_path("mismatch");
    rom_save::save(&path, &w, &info(&w), &ai()).unwrap();
    let other =
        rules_with("UPDATE game_constant SET value = value + 1 WHERE key = 'combat.min_damage';");
    match rom_save::load(&path, &other) {
        Err(SaveError::RulesMismatch {
            saved_fingerprint,
            rules_fingerprint,
            ..
        }) => {
            assert_ne!(saved_fingerprint, rules_fingerprint);
        }
        other => panic!("expected a rules mismatch, got {:?}", other.map(|_| ())),
    }
    let message = rom_save::load(&path, &other).err().unwrap().to_string();
    assert!(message.contains("save was made with rules"), "{message}");
    // The same rules load it.
    rom_save::load(&path, &rules).unwrap();
    // A different rules version string is refused as well.
    let versioned = rules_with("UPDATE schema_meta SET value='9.9.9' WHERE key='rules_version';");
    assert!(matches!(
        rom_save::load(&path, &versioned),
        Err(SaveError::RulesMismatch { .. })
    ));
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn damaged_and_missing_files_are_errors_not_panics() {
    let (rules, w) = small();
    assert!(matches!(
        rom_save::load(&temp_path("absent"), &rules),
        Err(SaveError::Io(_))
    ));
    let path = temp_path("damaged");
    std::fs::write(&path, b"this is not a database at all, just text padding").unwrap();
    assert!(rom_save::load(&path, &rules).is_err());
    rom_save::save(&path, &w, &info(&w), &ai()).unwrap();
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.pragma_update(None, "foreign_keys", "OFF").unwrap();
        conn.execute("UPDATE entity SET entity_type_id = 999999 WHERE id = 1", [])
            .unwrap();
    }
    assert!(rom_save::load(&path, &rules).is_err());
    rom_save::save(&path, &w, &info(&w), &ai()).unwrap();
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.pragma_update(None, "foreign_keys", "OFF").unwrap();
        conn.execute("UPDATE surface SET terrain = x'ff'", [])
            .unwrap();
    }
    assert!(matches!(
        rom_save::load(&path, &rules),
        Err(SaveError::Corrupt(_))
    ));
    rom_save::save(&path, &w, &info(&w), &ai()).unwrap();
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.pragma_update(None, "foreign_keys", "OFF").unwrap();
        conn.execute("UPDATE match SET format = 99", []).unwrap();
    }
    assert!(matches!(
        rom_save::load(&path, &rules),
        Err(SaveError::UnsupportedFormat { found: 99 })
    ));
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn saving_replaces_an_existing_file_and_leaves_no_partial_file() {
    let (rules, mut w) = small();
    let path = temp_path("replace");
    rom_save::save(&path, &w, &info(&w), &ai()).unwrap();
    ticks(&mut w, 5);
    rom_save::save(&path, &w, &info(&w), &ai()).unwrap();
    let (loaded, _, _) = rom_save::load(&path, &rules).unwrap();
    assert_eq!(loaded.hash(), w.hash());
    let mut part = path.as_os_str().to_owned();
    part.push(".part");
    assert!(!std::path::Path::new(&part).exists());
    std::fs::remove_file(&path).unwrap();
}

/// Task 117: a format 13 save (before the match end, the counters and the history) still loads,
/// with no humans, no end, zero counters and no history.
#[test]
fn a_format_13_save_loads_without_the_report_tables() {
    let rules = rules();
    let mut w = World::battle_scenario(rules.clone(), 3, 4).unwrap();
    w.set_humans(&[P1]).unwrap();
    ticks(&mut w, 30);
    assert!(w.tally(P1).is_some());
    let path = temp_path("format13");
    rom_save::save(&path, &w, &info(&w), &ai()).unwrap();
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch(
            "DROP TABLE match_human; DROP TABLE match_end; DROP TABLE player_stat;
             DROP TABLE player_gathered; DROP TABLE player_age_reached; DROP TABLE player_history;
             UPDATE match SET format = 13;",
        )
        .unwrap();
    }
    let (old, _, _) = rom_save::load(&path, &rules).unwrap();
    assert_eq!(old.tick(), w.tick());
    assert_eq!(old.entities().count(), w.entities().count());
    assert_eq!(old.humans().count(), 0);
    assert_eq!(old.match_end(), None);
    assert!(old.history().is_empty());
    assert_eq!(
        old.tally(P1).cloned().unwrap_or_default(),
        Default::default()
    );
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute("UPDATE match SET format = 12", []).unwrap();
    }
    assert!(matches!(
        rom_save::load(&path, &rules),
        Err(SaveError::UnsupportedFormat { found: 12 })
    ));
    std::fs::remove_file(&path).unwrap();
}

/// Task 144: a save keeps the cities' names, a renamed one included; a format 19 save (before
/// city names) loads with every city named from its owner's list in id order.
#[test]
fn city_names_are_saved_and_a_format_19_save_names_its_cities() {
    let rules = rules();
    let mut w = World::wealth_scenario(rules.clone(), 1, true).unwrap();
    ticks(&mut w, 10);
    let listed: Vec<(rom_sim::EntityId, String)> = w
        .city_names()
        .map(|(id, name)| (id, name.to_owned()))
        .collect();
    assert!(listed.len() >= 2, "{listed:?}");
    let (city, _) = listed[0];
    w.submit(rom_sim::Command {
        text: Some("Caput Mundi".into()),
        facing: None,
        ..command(&w, city, rom_sim::RENAME_CITY)
    })
    .unwrap();
    let path = temp_path("format19");
    rom_save::save(&path, &w, &info(&w), &ai()).unwrap();
    let (loaded, _, _) = rom_save::load(&path, &rules).unwrap();
    assert_eq!(loaded.city_name(city), Some("Caput Mundi"));
    assert_eq!(loaded.hash(), w.hash());
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch("ALTER TABLE city DROP COLUMN name; UPDATE match SET format = 19;")
            .unwrap();
    }
    let (old, _, _) = rom_save::load(&path, &rules).unwrap();
    let named: Vec<(rom_sim::EntityId, String)> = old
        .city_names()
        .map(|(id, name)| (id, name.to_owned()))
        .collect();
    assert_eq!(named, listed);
    std::fs::remove_file(&path).unwrap();
}

/// Task 147b: a format 20 save (before facings on construction orders and in the fog's
/// memory) loads with every such facing 0.
#[test]
fn a_format_20_save_loads_without_facings() {
    let rules = rules();
    let mut w = World::battle_scenario(rules.clone(), 3, 4).unwrap();
    ticks(&mut w, 30);
    let path = temp_path("format20");
    rom_save::save(&path, &w, &info(&w), &ai()).unwrap();
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch(
            "ALTER TABLE \"order\" DROP COLUMN facing; ALTER TABLE vision_memory DROP COLUMN facing;
             UPDATE match SET format = 20;",
        )
        .unwrap();
    }
    let (old, _, _) = rom_save::load(&path, &rules).unwrap();
    assert_eq!(old.hash(), w.hash());
    std::fs::remove_file(&path).unwrap();
}

/// Task 158: the city area option is saved and comes back (the hash with it); a format 21 save
/// (before the option) loads with the city area limiting building.
#[test]
fn the_city_area_option_is_saved_and_a_format_21_save_limits_building() {
    use rom_sim::CityArea;
    let rules = rules();
    let mut w = World::battle_scenario(rules.clone(), 3, 4).unwrap();
    w.set_city_area(CityArea::Free).unwrap();
    ticks(&mut w, 30);
    let path = temp_path("city-area");
    rom_save::save(&path, &w, &info(&w), &ai()).unwrap();
    let (loaded, _, _) = rom_save::load(&path, &rules).unwrap();
    assert_eq!(loaded.match_options().city_area, CityArea::Free);
    assert_eq!(loaded.hash(), w.hash());
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch(
            "ALTER TABLE match DROP COLUMN city_area; UPDATE match SET format = 21;",
        )
        .unwrap();
    }
    let (old, _, _) = rom_save::load(&path, &rules).unwrap();
    assert_eq!(old.match_options().city_area, CityArea::LimitsBuilding);
    assert_ne!(old.hash(), w.hash(), "the option is part of the hash");
    // The default saves and loads as itself.
    let plain = World::battle_scenario(rules.clone(), 3, 4).unwrap();
    rom_save::save(&path, &plain, &info(&plain), &ai()).unwrap();
    let (back, _, _) = rom_save::load(&path, &rules).unwrap();
    assert_eq!(back.match_options().city_area, CityArea::LimitsBuilding);
    assert_eq!(back.hash(), plain.hash());
    std::fs::remove_file(&path).unwrap();
}

/// Task 221: a capital move under way is saved and comes back, and finishes after the load as it
/// would have without it; a format 33 save (before the capital tables) loads without a move.
#[test]
fn a_pending_capital_move_survives_a_save() {
    let rules = rules();
    let owner = rom_sim::PlayerId(1);
    let key = |k: &str| rules.id_of(k).unwrap();
    let players = (0..=2)
        .map(|n| rom_sim::Player {
            id: rom_sim::PlayerId(n),
            team: n,
            faction: key("nation.romans"),
            age: key("age.ancient"),
            resources: rules.resources.keys().map(|r| (*r, 5_000)).collect(),
            techs: Default::default(),
        })
        .collect();
    let map = rom_sim::MapGrid::new(96, 96, vec![key("ter.plain"); 96 * 96]).unwrap();
    let mut w = World::new(rules.clone(), map, 3, players).unwrap();
    let at = |x: i32, y: i32| rom_sim::Pos::flat(x * 1000 + 500, y * 1000 + 500);
    w.place_for_setup(key("bld.city"), owner, at(20, 20))
        .unwrap();
    let city = w
        .place_for_setup(key("bld.city"), owner, at(70, 70))
        .unwrap();
    w.place_for_setup(key("bld.city"), rom_sim::PlayerId(2), at(20, 75))
        .unwrap();
    ticks(&mut w, 10);
    assert_ne!(w.capital(owner), Some(city));
    w.submit(command(&w, city, rom_sim::MOVE_CAPITAL)).unwrap();
    ticks(&mut w, 10);
    let going = w.capital_move(owner).expect("a move under way");
    let path = temp_path("capital-move");
    rom_save::save(&path, &w, &info(&w), &ai()).unwrap();
    let (mut loaded, _, _) = rom_save::load(&path, &rules).unwrap();
    assert_eq!(loaded.capital_move(owner), Some(going));
    assert_eq!(loaded.hash(), w.hash());
    let rest = going.ends - w.tick();
    ticks(&mut w, rest);
    ticks(&mut loaded, rest);
    assert_eq!(w.capital(owner), Some(city));
    assert_eq!(loaded.capital(owner), Some(city));
    assert_eq!(
        loaded.capital_move_ready(owner),
        w.capital_move_ready(owner)
    );
    assert_eq!(loaded.hash(), w.hash());
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch(
            "DROP TABLE capital_move; DROP TABLE player_effect; UPDATE match SET format = 33;",
        )
        .unwrap();
    }
    let (old, _, _) = rom_save::load(&path, &rules).unwrap();
    assert_eq!(old.capital_move(owner), None);
    std::fs::remove_file(&path).unwrap();
}
