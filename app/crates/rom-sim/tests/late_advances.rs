// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The last three age advances (task 216): each costs food and knowledge (the Age of Abundance
//! halves the last two), a player without the price cannot research it, and the bonuses of the
//! Age of Galactic War (all income) and the Galactic Federation (research time, every unit's
//! armour) apply once the advance is done. The scenario runs twice for equal hashes.

use rom_rules::{Context, DefId, Rules, build_rules_db};
use rom_sim::{Command, EntityId, MapGrid, Player, PlayerId, Pos, SimError, World};
use std::{collections::BTreeMap, sync::Arc};

const OWNER: PlayerId = PlayerId(1);

fn rules() -> Arc<Rules> {
    let conn = build_rules_db(
        include_str!("../../../db/schema.sql"),
        include_str!("../../../db/seed.sql"),
    )
    .unwrap();
    Arc::new(Rules::load(&conn).unwrap())
}

fn id(rules: &Rules, key: &str) -> DefId {
    rules.id_of(key).unwrap_or_else(|| panic!("{key}"))
}

/// A player in age `age` with every track research and every age advance up to that age, and
/// `balance(resource)` of each resource; a town, a library and a fusion plant on a flat map.
fn world(rules: &Arc<Rules>, age: &str, balance: impl Fn(DefId) -> i64) -> (World, EntityId) {
    let ordinal = rules.ages[&id(rules, age)].ordinal;
    let techs: BTreeMap<DefId, u32> = rules
        .techs
        .iter()
        .filter(|(key, t)| {
            !t.track.is_empty()
                || rules
                    .def(**key)
                    .key
                    .strip_prefix("tech.")
                    .and_then(|k| rules.id_of(k))
                    .and_then(|a| rules.ages.get(&a))
                    .is_some_and(|a| a.ordinal <= ordinal)
        })
        .map(|(k, _)| (*k, 1))
        .collect();
    let player = Player {
        id: OWNER,
        team: 1,
        age: id(rules, age),
        faction: id(rules, "nation.romans"),
        resources: rules.resources.keys().map(|r| (*r, balance(*r))).collect(),
        techs,
    };
    let plain = id(rules, "ter.plain");
    let mut w = World::new(
        rules.clone(),
        MapGrid::new(64, 64, vec![plain; 4096]).unwrap(),
        7,
        vec![player],
    )
    .unwrap()
    .with_elimination(rom_sim::Elimination::Capital)
    .unwrap();
    w.place_for_setup(id(rules, "bld.city"), OWNER, Pos::flat(56_500, 56_500))
        .unwrap();
    let library = w
        .spawn(id(rules, "bld.library"), OWNER, Pos::flat(10_000, 10_000))
        .unwrap();
    w.spawn(
        id(rules, "bld.fusion_plant"),
        OWNER,
        Pos::flat(30_000, 10_000),
    )
    .unwrap();
    (w, library)
}

fn research(w: &mut World, library: EntityId, tech: &str) -> Result<rom_sim::OrderId, SimError> {
    w.submit(Command {
        player: OWNER,
        executor: library,
        kind: "research".into(),
        subject: Some(id(w.rules(), tech)),
        target_entity: None,
        target_pos: None,
        queue: true,
        text: None,
        facing: None,
    })
}

fn player(w: &World) -> &Player {
    w.players().next().unwrap()
}

/// Steps until the player reaches `age`, within `limit` ticks.
fn reach(w: &mut World, age: &str, limit: u64) {
    let age = id(w.rules(), age);
    for _ in 0..limit {
        if player(w).age == age {
            return;
        }
        w.step();
    }
    panic!("age not reached in {limit} ticks");
}

/// The advances into ages 12, 13 and 14: food and knowledge, the last two at half price in the
/// Age of Abundance; one food short refuses the research and changes nothing, the full price
/// starts it, takes it from the store and reaches the age.
#[test]
fn each_late_advance_needs_its_price() {
    let rules = rules();
    let (food, knowledge) = (id(&rules, "res.food"), id(&rules, "res.knowledge"));
    for (from, advance, to, half) in [
        (
            "age.expansion",
            "tech.age.abundance",
            "age.abundance",
            false,
        ),
        ("age.abundance", "tech.age.galactic", "age.galactic", true),
        (
            "age.galactic",
            "tech.age.federation",
            "age.federation",
            true,
        ),
    ] {
        let tech = id(&rules, advance);
        let listed: BTreeMap<DefId, i64> = rules
            .cost_of(tech, &Default::default())
            .into_iter()
            .collect();
        assert_eq!(listed.keys().copied().collect::<Vec<_>>(), {
            let mut both = vec![food, knowledge];
            both.sort();
            both
        });
        assert!(
            listed.values().all(|a| *a >= 80_000),
            "{advance}: {listed:?}"
        );
        let (w, _) = world(&rules, from, |_| 0);
        let price: BTreeMap<DefId, i64> = w.price(OWNER, tech).into_iter().collect();
        let expected: BTreeMap<DefId, i64> = listed
            .iter()
            .map(|(r, a)| (*r, if half { a * 50 / 100 } else { *a }))
            .collect();
        assert_eq!(price, expected, "{advance}");

        let short = price[&food] - 1;
        let (mut w, library) = world(&rules, from, |r| if r == food { short } else { 10_000_000 });
        let hash = w.hash();
        assert_eq!(
            research(&mut w, library, advance),
            Err(SimError::InsufficientResources)
        );
        assert_eq!(hash, w.hash(), "{advance}");
        w.grant(OWNER, food, 1).unwrap();
        let before = player(&w).resources.clone();
        research(&mut w, library, advance).unwrap();
        assert_eq!(player(&w).resources[&food], before[&food] - price[&food]);
        assert_eq!(
            player(&w).resources[&knowledge],
            before[&knowledge] - price[&knowledge]
        );
        reach(&mut w, to, 10_000);
    }
}

/// What the scenario measured: energy income, armour of a civilian, of a soldier and of a
/// building, and the research time of a library project, before and after each advance.
#[derive(Debug, PartialEq, Eq)]
struct Bonuses {
    income: [i64; 3],
    armour: [[i64; 3]; 2],
    research: [i64; 2],
    hash: u64,
}

fn armour(w: &World, keys: [&str; 3]) -> [i64; 3] {
    keys.map(|key| {
        let def = id(w.rules(), key);
        let base = w.rules().entity_types[&def].armor;
        w.rules().entity_stat(
            "armor",
            def,
            base,
            &w.active_sources(OWNER),
            &Context::default(),
        )
    })
}

fn research_ticks(w: &World, tech: &str) -> i64 {
    let def = id(w.rules(), tech);
    w.rules().entity_stat(
        "research_time",
        def,
        w.rules().techs[&def].research_ticks,
        &w.active_sources(OWNER),
        &Context::default(),
    )
}

/// An Abundance-age player advances to the Age of Galactic War and then to the Galactic
/// Federation, and starts the Unification project.
fn bonuses(rules: &Arc<Rules>) -> Bonuses {
    let (mut w, library) = world(rules, "age.abundance", |_| 10_000_000);
    let energy = id(rules, "res.energy");
    let kinds = ["unit.citizen", "unit.rifleman", "bld.library"];
    let mut income = [w.income(OWNER, energy).effective, 0, 0];
    let mut armours = [armour(&w, kinds), [0; 3]];
    research(&mut w, library, "tech.age.galactic").unwrap();
    reach(&mut w, "age.galactic", 10_000);
    income[1] = w.income(OWNER, energy).effective;
    let before = research_ticks(&w, "tech.unification");
    research(&mut w, library, "tech.age.federation").unwrap();
    reach(&mut w, "age.federation", 10_000);
    income[2] = w.income(OWNER, energy).effective;
    armours[1] = armour(&w, kinds);
    let after = research_ticks(&w, "tech.unification");
    research(&mut w, library, "tech.unification").unwrap();
    w.step();
    let order = &w.entity(library).unwrap().orders()[0];
    assert_eq!(order.total_ticks, Some(after as u64));
    for _ in 0..200 {
        w.step();
    }
    Bonuses {
        income,
        armour: armours,
        research: [before, after],
        hash: w.hash(),
    }
}

#[test]
fn late_advance_bonuses_apply_after_the_advance() {
    let rules = rules();
    let first = bonuses(&rules);
    assert_eq!(first, bonuses(&rules));
    let [abundance, war, federation] = first.income;
    assert!(abundance > 0, "{first:?}");
    // The Age of Galactic War: +25 % to all income.
    assert_eq!(war, abundance * 125 / 100, "{first:?}");
    assert_eq!(federation, war);
    // The Galactic Federation: every unit's armour +2, buildings' unchanged.
    let [
        [citizen, rifleman, library],
        [citizen2, rifleman2, library2],
    ] = first.armour;
    assert_eq!(
        (citizen2, rifleman2, library2),
        (citizen + 2, rifleman + 2, library)
    );
    // … and research a quarter faster (research time × 0.8).
    let [before, after] = first.research;
    assert_eq!(after, before * 80 / 100, "{first:?}");
}
