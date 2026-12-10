// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
use rom_rules::{
    ActiveSources, ClaimMode, Condition, Context, DefId, Layer, ModifierOp, Owned, RegionKind,
    Rules, RulesError, StarRegion, TechEffectKind, TechKind, build_rules_db,
};
use rusqlite::Connection;

const SCHEMA: &str = include_str!("../../../db/schema.sql");
const SEED: &str = include_str!("../../../db/seed.sql");
const TINY: &str = "
    INSERT INTO def(id,kind,key,name) VALUES
        (10,'entity_type','node.test','Test node'),
        (20,'tech','tech.test','Test technology'),
        (30,'tech','tech.other','Other technology'),
        (40,'resource','res.food','Food'),
        (41,'resource','res.timber','Timber');
    INSERT INTO entity_type(id,class,build_ticks) VALUES (10,'node',123);
    INSERT INTO tech(id,kind,research_ticks) VALUES (20,'upgrade',10),(30,'upgrade',10);
    INSERT INTO resource(id,kind,abbrev) VALUES (40,'base','F'),(41,'base','T');
    INSERT INTO tag(id,key) VALUES (1,'test');
    INSERT INTO def_tag VALUES (10,1);
    INSERT INTO stat(key,scope) VALUES
        ('hp','entity'),('build_time','entity'),('cost.all','entity'),
        ('cost.food','entity'),('cost.timber','entity'),('research_time','player');
";

fn seed_db() -> Connection {
    build_rules_db(SCHEMA, SEED).unwrap()
}

fn seed() -> Rules {
    Rules::load(&seed_db()).unwrap()
}

fn tiny(extra: &str) -> Rules {
    let conn = build_rules_db(SCHEMA, &format!("{TINY}\n{extra}")).unwrap();
    Rules::load(&conn).unwrap()
}

fn sources(rules: &Rules, keys: &[&str]) -> ActiveSources {
    keys.iter().map(|key| rules.id_of(key).unwrap()).collect()
}

fn stat(rules: &Rules, active: &ActiveSources) -> i64 {
    rules.entity_stat("hp", DefId(10), 100, active, &Context::default())
}

#[test]
fn loads_seed() {
    let rules = seed();
    let citizen = rules
        .entity_type(rules.id_of("unit.citizen").unwrap())
        .unwrap();
    assert!(citizen.movement.is_some());
    assert!(citizen.builder.is_some());
    assert_eq!(citizen.harvester.len(), 4);
    let temple = rules.id_of("bld.temple").unwrap();
    assert!(rules.entity_type(temple).unwrap().producer.is_some());
    assert_eq!(rules.key(temple), "bld.temple");
    assert!(rules.definition_count() > 50);
    assert_eq!(rules.constant("sim.ticks_per_second"), Some(20));
    assert_eq!(rules.constant("absent"), None);
    let melee = rules
        .damage_classes
        .values()
        .find(|row| row.key == "melee")
        .unwrap()
        .id;
    let structure = rules
        .armor_classes
        .values()
        .find(|row| row.key == "structure")
        .unwrap()
        .id;
    // Task 71: melee does 150 % to structures (was 50 %).
    assert_eq!(rules.damage_pct(melee, structure), 150);
    assert_eq!(rules.damage_pct(999, 999), 100);
    let priest = rules.id_of("unit.priest").unwrap();
    assert!(
        rules.production[&temple]
            .iter()
            .any(|row| row.product_def_id == priest)
    );
    assert!(
        rules.production_by_product[&priest]
            .iter()
            .any(|row| row.producer_type_id == temple)
    );
    assert_eq!(citizen.weapons[0].targets[0].layer, Layer::Ground);
}

#[test]
fn seed_validates() {
    assert_eq!(seed().validate(), vec![]);
}

/// The Age of Abundance halves every price (task 214; it made everything free before) and leaves
/// build times as they are.
#[test]
fn abundance_halves_every_price() {
    let rules = seed();
    let active = sources(&rules, &["tech.age.abundance"]);
    let none = ActiveSources::new();
    let spearman = rules.id_of("unit.spearman").unwrap();
    assert_eq!(rules.cost_of(spearman, &active).len(), 2);
    assert_eq!(
        rules.build_ticks(spearman, &active),
        rules.build_ticks(spearman, &none)
    );
    let mut halved = 0;
    for def in rules.definitions.iter().flatten() {
        let full = rules.cost_of(def.id, &none);
        let half: Vec<_> = full.iter().map(|(r, a)| (*r, a * 50 / 100)).collect();
        assert_eq!(rules.cost_of(def.id, &active), half, "{}", def.key);
        halved += usize::from(full.iter().any(|(_, a)| *a > 1));
    }
    assert!(halved > 100, "{halved}");
}

/// Task 209: a unit costs its price before the task times the factor of the age it first appears
/// in (1 in the ancient age, 2.4 in the modern, 10 from the spacefaring age), its ramp too,
/// rounded to tidy numbers; the space-age battleship at least ten times its old price.
#[test]
fn unit_prices_rise_with_the_age_they_arrive_in() {
    let rules = seed();
    let price = |key: &str| -> Vec<(String, i64, i64)> {
        let mut rows: Vec<_> = rules.costs[&rules.id_of(key).unwrap()]
            .iter()
            .map(|c| (rules.key(c.resource_id).to_string(), c.amount, c.ramp))
            .collect();
        rows.sort();
        rows
    };
    let times = |old: &[(&str, i64, i64)], pct: i64| -> Vec<(String, i64, i64)> {
        let mut rows: Vec<_> = old
            .iter()
            .map(|(resource, amount, ramp)| {
                let step = if amount * pct < 100_000 { 5 } else { 10 };
                let tidy = if pct == 100 {
                    *amount
                } else {
                    (amount * pct + 50 * step) / (100 * step) * step
                };
                (resource.to_string(), tidy, (ramp * pct + 50) / 100)
            })
            .collect();
        rows.sort();
        rows
    };
    let age = |key: &str| {
        let first = rules.entity_types[&rules.id_of(key).unwrap()].first_age_id;
        rules.ages[&first.unwrap()].ordinal
    };
    // Prices of 0.178.0: resource, amount, ramp.
    let spearman = [("res.food", 40, 1), ("res.timber", 20, 1)];
    let tank = [
        ("res.food", 114, 2),
        ("res.metal", 76, 1),
        ("res.oil", 38, 1),
    ];
    let corvette = [("res.metal", 300, 6), ("res.energy", 150, 3)];
    let battleship = [("res.metal", 1200, 24), ("res.energy", 500, 10)];
    assert_eq!((age("unit.spearman"), age("unit.tank")), (0, 6));
    assert_eq!((age("unit.corvette"), age("unit.battleship")), (10, 12));
    assert_eq!(price("unit.spearman"), times(&spearman, 100));
    assert_eq!(price("unit.tank"), times(&tank, 240));
    assert_eq!(price("unit.corvette"), times(&corvette, 1000));
    assert_eq!(price("unit.battleship"), times(&battleship, 1000));
    let mut old = battleship.to_vec();
    old.sort();
    for ((_, new, _), (_, old, _)) in price("unit.battleship").iter().zip(old) {
        assert!(*new >= 10 * old, "{new} < 10 × {old}");
    }
}

/// Task 214: the library's researches cost the unit factor to the power 1.25 (the Fusion age's
/// advance, which needs the Automation age, 4.95 times; a track level of the space ages 17.8
/// times); every other research keeps the unit factor.
#[test]
fn library_research_prices_climb_more_steeply_than_other_research() {
    let rules = seed();
    let amount = |key: &str, resource: &str| {
        rules.costs[&rules.id_of(key).unwrap()]
            .iter()
            .find(|c| rules.key(c.resource_id) == resource)
            .unwrap()
            .amount
    };
    // Authored: a track level `l` costs 100 × (l + 1) food, the advance into age `a` 250 × a.
    assert_eq!(amount("tech.science.7", "res.food"), 800 * 3);
    assert_eq!(amount("tech.age.fusion", "res.food"), 11_140);
    assert_eq!(amount("tech.science.11", "res.food"), 1200 * 1780 / 100);
    // A granary research of the Automation age: 100 × 9 wealth at the unit factor 3.6.
    assert_eq!(amount("tech.hydroponics", "res.wealth"), 900 * 360 / 100);
}

/// Task 214 (owner, 2026-12-06): the automated colony and its research come in the Spacefaring
/// age (key `age.starfaring`), not in the Age of Abundance; the research pays the steeper factor
/// of that age (100 × 11 wealth and 50 × 11 knowledge, 17.8 times). And nothing becomes free:
/// the Age of Abundance halves every price.
#[test]
fn automated_colonies_come_in_the_spacefaring_age_and_abundance_halves_prices() {
    let rules = seed();
    let id = |key: &str| rules.id_of(key).unwrap();
    let (research, colony) = (id("tech.auto_colonies"), id("bld.auto_colony"));
    let owned = Owned::new();
    assert!(rules.is_unlocked(research, &sources(&rules, &["age.starfaring"]), &owned));
    assert!(!rules.is_unlocked(research, &sources(&rules, &["age.fusion"]), &owned));
    let spacefaring = sources(&rules, &["age.starfaring", "tech.auto_colonies"]);
    assert!(rules.is_unlocked(colony, &spacefaring, &owned));
    assert!(!rules.is_unlocked(colony, &sources(&rules, &["age.starfaring"]), &owned));
    assert_eq!(
        rules.entity_types[&colony].first_age_id,
        Some(id("age.starfaring"))
    );
    let price = |active: &ActiveSources| {
        let mut price: Vec<(String, i64)> = rules
            .cost_of(research, active)
            .into_iter()
            .map(|(r, n)| (rules.key(r).to_string(), n))
            .collect();
        price.sort();
        price
    };
    let none = ActiveSources::new();
    assert_eq!(
        price(&none),
        [
            ("res.knowledge".into(), 9790),
            ("res.wealth".into(), 19_580)
        ]
    );
    let abundance = sources(&rules, &["tech.age.abundance"]);
    assert_eq!(
        price(&abundance),
        [("res.knowledge".into(), 4895), ("res.wealth".into(), 9790)]
    );
}

/// Task 214: food keeps pace in the late ages: the granary's researches from the Modern to the
/// Spacefaring age, and a food step at each advance from the Modern to the Spacefaring age that
/// raises the commerce cap with it.
#[test]
fn late_food_researches_and_steps_raise_food_income() {
    let rules = seed();
    let granary = [
        "tech.agriculture",
        "tech.crop_rotation",
        "tech.food_processing",
    ];
    let ladder = [
        "tech.mechanised_farming",
        "tech.hydroponics",
        "tech.vertical_farming",
        "tech.food_synthesis",
    ];
    let advances: Vec<String> = [
        "classical",
        "medieval",
        "gunpowder",
        "enlightenment",
        "industrial",
        "modern",
        "information",
        "automation",
        "fusion",
        "starfaring",
    ]
    .iter()
    .map(|age| format!("tech.age.{age}"))
    .collect();
    let with = |keys: &[&str]| sources(&rules, keys);
    let food = |active: &ActiveSources| rules.player_stat("income.food", 1000, active);
    assert_eq!(food(&with(&granary)), 1450);
    let all: Vec<&str> = granary.iter().chain(&ladder).copied().collect();
    assert_eq!(food(&with(&all)), 2600);
    // Each later research needs the one before it.
    for pair in ladder.windows(2) {
        let (before, after) = (rules.id_of(pair[0]).unwrap(), rules.id_of(pair[1]).unwrap());
        assert!(
            rules.prerequisites[&after]
                .iter()
                .any(|p| p.requires_def_id == before),
            "{}",
            pair[1]
        );
    }
    // The advances: food 1.92 times as much as any other resource by the Spacefaring age, and
    // the commerce cap as much.
    let ages: Vec<&str> = advances.iter().map(String::as_str).collect();
    let active = with(&ages);
    let timber = rules.player_stat("income.timber", 1000, &active);
    let ratio = food(&active) * 1000 / timber;
    assert!((1900..=1930).contains(&ratio), "food / timber {ratio}");
    let cap = rules.player_stat("commerce_cap", 1000, &active);
    assert!(cap * 1000 / timber >= 1900, "cap {cap}, timber {timber}");
}

#[test]
fn religion_extends_temple_border() {
    let rules = seed();
    let active = sources(&rules, &["tech.religion"]);
    for (key, expected) in [("bld.temple", 4000), ("bld.barracks", 2000)] {
        assert_eq!(
            rules.entity_stat(
                "border_radius",
                rules.id_of(key).unwrap(),
                2000,
                &active,
                &Context::default()
            ),
            expected
        );
    }
}

#[test]
fn religion_pct_on_city_hp() {
    let rules = seed();
    let active = sources(&rules, &["tech.religion"]);
    assert_eq!(
        rules.entity_stat(
            "hp",
            rules.id_of("bld.city").unwrap(),
            1200,
            &active,
            &Context::default()
        ),
        1500
    );
}

#[test]
fn relics_are_wealth_nodes_instead_of_rare_research_bonuses() {
    let rules = seed();
    assert!(rules.id_of("rare.relics").is_none());
    let node = rules.entity_types[&rules.id_of("node.relics").unwrap()]
        .node
        .as_ref()
        .unwrap();
    assert_eq!(node.resource_id, rules.id_of("res.wealth").unwrap());
    assert_eq!(node.income, 20);
}

#[test]
fn op_order_set_add_pct_mul() {
    let rules = tiny(
        "INSERT INTO modifier(source_def_id,stat_key,op,value) VALUES
        (20,'hp','mul',133),(20,'hp','pct',17),(20,'hp','add',9),(20,'hp','set',101);",
    );
    // (101 + 9) * 117 / 100 = 128; 128 * 133 / 100 = 170.
    assert_eq!(stat(&rules, &ActiveSources::from([DefId(20)])), 170);
}

#[test]
fn largest_set_wins_and_negative_rounding_is_toward_zero() {
    let rules = tiny(
        "INSERT INTO modifier(source_def_id,stat_key,op,value) VALUES
        (20,'hp','set',-11),(20,'hp','set',-9),(20,'hp','pct',50),
        (20,'hp','mul',150),(20,'hp','mul',50);",
    );
    // -9 * 150 / 100 = -13; -13 * 150 / 100 = -19; -19 * 50 / 100 = -9.
    assert_eq!(stat(&rules, &ActiveSources::from([DefId(20)])), -9);
}

#[test]
fn stack_group_keeps_strongest() {
    let rules = tiny(
        "INSERT INTO modifier(source_def_id,stat_key,op,value,stack_group) VALUES
        (20,'hp','pct',10,'same'),(30,'hp','pct',25,'same');",
    );
    assert_eq!(
        stat(&rules, &ActiveSources::from([DefId(20), DefId(30)])),
        125
    );
}

#[test]
fn stack_groups_compare_absolute_values_and_keep_ops_separate() {
    let rules = tiny(
        "INSERT INTO modifier(source_def_id,stat_key,op,value,stack_group) VALUES
        (20,'hp','pct',10,'same'),(30,'hp','pct',-25,'same'),
        (20,'hp','add',20,'same'),(30,'hp','add',-5,'same');",
    );
    assert_eq!(
        stat(&rules, &ActiveSources::from([DefId(20), DefId(30)])),
        90
    );
}

#[test]
fn stack_group_ties_use_lowest_modifier_id() {
    let rules = tiny(
        "INSERT INTO modifier(id,source_def_id,stat_key,op,value,stack_group) VALUES
        (2,20,'hp','pct',25,'same'),(1,30,'hp','pct',-25,'same');",
    );
    assert_eq!(
        stat(&rules, &ActiveSources::from([DefId(20), DefId(30)])),
        75
    );
}

#[test]
fn condition_requires_context_flag() {
    for (condition, context) in [
        (
            "in_own_territory",
            Context {
                in_own_territory: true,
                ..Context::default()
            },
        ),
        (
            "in_enemy_territory",
            Context {
                in_enemy_territory: true,
                ..Context::default()
            },
        ),
        (
            "garrisoned",
            Context {
                garrisoned: true,
                ..Context::default()
            },
        ),
        (
            "near_supply",
            Context {
                near_supply: true,
                ..Context::default()
            },
        ),
        (
            "entrenched",
            Context {
                entrenched: true,
                ..Context::default()
            },
        ),
        (
            "on_high_ground",
            Context {
                on_high_ground: true,
                ..Context::default()
            },
        ),
    ] {
        let rules = tiny(&format!(
            "INSERT INTO modifier(source_def_id,stat_key,op,value,condition) VALUES (20,'hp','add',10,'{condition}');"
        ));
        let active = ActiveSources::from([DefId(20)]);
        assert_eq!(stat(&rules, &active), 100, "{condition}");
        assert_eq!(
            rules.entity_stat("hp", DefId(10), 100, &active, &context),
            110,
            "{condition}"
        );
    }
}

#[test]
fn simulation_dependent_effects_are_exposed_but_not_applied() {
    let rules = tiny("INSERT INTO modifier(source_def_id,stat_key,op,value,aura_radius,duration_ticks,applies_to) VALUES
        (20,'hp','add',10,0,NULL,'owner'),(20,'hp','add',20,NULL,0,'owner'),
        (20,'hp','add',30,NULL,NULL,'allies'),(20,'hp','add',40,NULL,NULL,'enemies'),
        (20,'hp','add',50,NULL,NULL,'everyone');");
    assert_eq!(stat(&rules, &ActiveSources::from([DefId(20)])), 100);
    assert_eq!(rules.modifiers_from(DefId(20)).len(), 5);
    assert_eq!(rules.modifiers_from(DefId(999)).len(), 0);
    assert_eq!(rules.modifiers_from(DefId(20))[0].aura_radius, Some(0));
    assert_eq!(rules.modifiers_from(DefId(20))[1].duration_ticks, Some(0));
}

/// Task 221: a timed effect in force comes in as a stacked source; its rows with a duration
/// count then, and never from an active source.
#[test]
fn timed_rows_count_from_a_source_in_force() {
    let rules = tiny(
        "INSERT INTO modifier(source_def_id,stat_key,op,value,duration_ticks) VALUES
        (20,'hp','pct',-20,600),(20,'hp','add',5,NULL);",
    );
    let none = ActiveSources::new();
    let in_force = rom_rules::StackedSources::from([(DefId(20), 1)]);
    let context = Context::default();
    assert_eq!(
        rules.entity_stat_stacked("hp", DefId(10), 100, &none, &in_force, &context),
        84
    );
    assert_eq!(stat(&rules, &ActiveSources::from([DefId(20)])), 105);
}

#[test]
fn targeting_accepts_exact_def_or_tag_or_no_target() {
    let rules = tiny(
        "INSERT INTO modifier(source_def_id,stat_key,op,value,target_def_id,target_tag_id) VALUES
        (20,'hp','add',1,10,NULL),(20,'hp','add',2,NULL,1),
        (20,'hp','add',4,NULL,NULL),(20,'hp','add',8,20,NULL),
        (20,'hp','add',16,20,1);",
    );
    assert_eq!(stat(&rules, &ActiveSources::from([DefId(20)])), 123);
    assert_eq!(stat(&rules, &ActiveSources::new()), 100);
}

#[test]
fn mul_steps_follow_modifier_ids_across_sources() {
    let rules = tiny(
        "INSERT INTO modifier(id,source_def_id,stat_key,op,value) VALUES
        (1,30,'hp','mul',133),(2,20,'hp','mul',150);",
    );
    assert_eq!(
        rules.entity_stat(
            "hp",
            DefId(10),
            1,
            &ActiveSources::from([DefId(20), DefId(30)]),
            &Context::default()
        ),
        1
    );
}

#[test]
fn costs_apply_all_then_resource_stat_and_clamp_to_zero() {
    let rules = tiny(
        "INSERT INTO cost(def_id,resource_id,amount,ramp) VALUES (10,40,100,999),(10,41,5,999);
        INSERT INTO modifier(source_def_id,stat_key,op,value) VALUES
        (20,'cost.all','add',10),(20,'cost.food','pct',50),(20,'cost.timber','add',-100),
        (20,'build_time','pct',-50);",
    );
    let active = ActiveSources::from([DefId(20)]);
    assert_eq!(
        rules.cost_of(DefId(10), &active),
        vec![(DefId(40), 165), (DefId(41), 0)]
    );
    assert_eq!(rules.build_ticks(DefId(10), &active), 61);
}

#[test]
fn extreme_integer_values_do_not_wrap() {
    let rules = tiny(
        "INSERT INTO modifier(source_def_id,stat_key,op,value,stack_group) VALUES
        (20,'hp','pct',-9223372036854775808,'extreme'),
        (30,'hp','pct',9223372036854775807,'extreme');",
    );
    assert_eq!(
        stat(&rules, &ActiveSources::from([DefId(20), DefId(30)])),
        i64::MIN + 100
    );
}

#[test]
fn priest_needs_classical_age() {
    let rules = seed();
    let priest = rules.id_of("unit.priest").unwrap();
    assert!(!rules.is_unlocked(priest, &ActiveSources::new(), &Owned::new()));
    assert!(rules.is_unlocked(priest, &sources(&rules, &["age.classical"]), &Owned::new()));
}

#[test]
fn age_requirement_met_by_later_age() {
    let rules = seed();
    let temple = rules.id_of("bld.temple").unwrap();
    for (age, expected) in [
        ("age.ancient", false),
        ("age.classical", true),
        ("age.medieval", true),
    ] {
        assert_eq!(
            rules.is_unlocked(
                temple,
                &sources(&rules, &[age, "tech.civic.1"]),
                &Owned::new()
            ),
            expected
        );
    }
}

#[test]
fn prerequisites_are_and_of_or_groups_and_owned_types_are_distinct_from_sources() {
    let rules = tiny("INSERT INTO prerequisite VALUES (30,20,0),(30,10,0),(30,40,1);");
    // A resource is not a supported prerequisite, even if active or owned.
    assert!(!rules.is_unlocked(
        DefId(30),
        &ActiveSources::from([DefId(20), DefId(40)]),
        &Owned::from([DefId(40)])
    ));
    let rules = tiny(
        "INSERT INTO def(id,kind,key,name) VALUES (11,'entity_type','node.other','Other node');
        INSERT INTO entity_type(id,class) VALUES (11,'node');
        INSERT INTO prerequisite VALUES (30,20,0),(30,10,0),(30,11,1);",
    );
    assert!(!rules.is_unlocked(
        DefId(30),
        &ActiveSources::from([DefId(20), DefId(10)]),
        &Owned::new()
    ));
    assert!(rules.is_unlocked(
        DefId(30),
        &ActiveSources::new(),
        &Owned::from([DefId(10), DefId(11)])
    ));
    assert!(rules.is_unlocked(DefId(20), &ActiveSources::new(), &Owned::new()));
}

#[test]
fn availability_inherits_from_parent_faction() {
    let rules = tiny("INSERT INTO def(id,kind,key,name) VALUES
        (50,'faction','race.test','Test race'),(51,'faction','bloc.test','Test bloc'),
        (52,'faction','nation.test','Test nation'),(53,'faction','nation.other','Other nation');
        INSERT INTO faction(id,kind,parent_id) VALUES (50,'race',NULL),(51,'bloc',50),(52,'nation',51),(53,'nation',NULL);
        INSERT INTO availability VALUES (10,50);");
    assert!(rules.is_available(DefId(10), DefId(52)));
    assert!(rules.is_available(DefId(10), DefId(50)));
    assert!(!rules.is_available(DefId(10), DefId(53)));
    assert!(rules.is_available(DefId(20), DefId(53)));
}

fn assert_problem(extra: &str, invariant: &str, keys: &[&str]) {
    let conn = seed_db();
    conn.execute_batch(extra).unwrap();
    let problems = Rules::load(&conn).unwrap().validate();
    assert!(
        problems
            .iter()
            .any(|problem| problem.message.contains(invariant)
                && keys.iter().all(|key| problem.message.contains(key))),
        "{problems:#?}"
    );
}

#[test]
fn prerequisite_cycle_is_reported() {
    assert_problem(
        "INSERT INTO prerequisite SELECT a.id,b.id,0 FROM def a,def b
        WHERE (a.key='tech.religion' AND b.key='unit.priest');
        INSERT INTO prerequisite SELECT a.id,b.id,1 FROM def a,def b WHERE a.key='unit.priest' AND b.key='tech.religion';",
        "prerequisite cycle",
        &["tech.religion", "unit.priest"],
    );
}

#[test]
fn prerequisite_cycles_of_any_length_and_upgrade_loops_are_reported() {
    assert_problem(
        "INSERT INTO prerequisite SELECT a.id,b.id,0 FROM def a,def b WHERE
        (a.key='tech.religion' AND b.key='bld.temple') OR
        (a.key='age.classical' AND b.key='unit.priest');
        INSERT INTO prerequisite SELECT a.id,b.id,1 FROM def a,def b WHERE a.key='unit.priest' AND b.key='tech.religion';",
        "prerequisite cycle",
        &[
            "tech.religion",
            "unit.priest",
            "bld.temple",
            "age.classical",
        ],
    );
    assert_problem(
        "UPDATE entity_type SET upgrades_from_id=id WHERE id=(SELECT id FROM def WHERE key='unit.citizen');",
        "upgrade chain cycle",
        &["unit.citizen"],
    );
    assert_problem("UPDATE entity_type SET upgrades_from_id=(SELECT id FROM def WHERE key='unit.priest') WHERE id=(SELECT id FROM def WHERE key='unit.citizen');
        UPDATE entity_type SET upgrades_from_id=(SELECT id FROM def WHERE key='unit.citizen') WHERE id=(SELECT id FROM def WHERE key='unit.priest');", "upgrade chain cycle", &["unit.citizen", "unit.priest"]);
}

#[test]
fn production_mode_mismatch_is_reported() {
    assert_problem(
        "UPDATE production SET mode='research' WHERE product_def_id=(SELECT id FROM def WHERE key='unit.priest');",
        "production",
        &["unit.priest", "bld.temple"],
    );
    assert_problem(
        "UPDATE production SET mode='train' WHERE product_def_id=(SELECT id FROM def WHERE key='tech.religion');",
        "production",
        &["tech.religion"],
    );
}

#[test]
fn missing_production_components_are_reported() {
    assert_problem(
        "DELETE FROM et_producer WHERE entity_type_id=(SELECT id FROM def WHERE key='bld.temple');",
        "production",
        &["bld.temple", "unit.priest"],
    );
    assert_problem(
        "DELETE FROM et_builder;",
        "production",
        &["unit.citizen", "bld.temple"],
    );
}

#[test]
fn weapon_without_target_is_reported() {
    assert_problem(
        "DELETE FROM et_weapon_target WHERE weapon_id IN (SELECT id FROM et_weapon WHERE entity_type_id=(SELECT id FROM def WHERE key='unit.spearman'));",
        "no target layers",
        &["unit.spearman"],
    );
}

#[test]
fn targeted_player_stat_is_reported() {
    assert_problem(
        "INSERT INTO modifier(source_def_id,stat_key,op,value,target_def_id) SELECT d.id,'research_time','add',1,u.id FROM def d, def u WHERE d.key='tech.religion' AND u.key='unit.citizen';",
        "player stat",
        &["research_time", "tech.religion", "unit.citizen"],
    );
    // Task 215: a player stat may name one research (the research time of that research only).
    let conn = seed_db();
    conn.execute_batch(
        "INSERT INTO modifier(source_def_id,stat_key,op,value,target_def_id) SELECT id,'research_time','add',1,id FROM def WHERE key='tech.religion';",
    )
    .unwrap();
    let problems = Rules::load(&conn).unwrap().validate();
    assert!(
        !problems.iter().any(|p| p.message.contains("player stat")),
        "{problems:?}"
    );
    assert_problem(
        "INSERT INTO modifier(source_def_id,stat_key,op,value,target_tag_id) SELECT id,'research_time','add',1,(SELECT id FROM tag WHERE key='city') FROM def WHERE key='tech.religion';",
        "player stat",
        &["research_time", "tech.religion", "city"],
    );
}

#[test]
fn wrong_tech_effect_targets_are_reported() {
    for effect in ["set_age", "unlock", "change_faction", "upgrade_type"] {
        for target in ["NULL", "(SELECT id FROM def WHERE key='res.food')"] {
            assert_problem(
                &format!(
                    "INSERT INTO tech_effect(tech_id,effect,target_def_id) SELECT id,'{effect}',{target} FROM def WHERE key='tech.religion';"
                ),
                "tech_effect",
                &["tech.religion"],
            );
        }
    }
}

#[test]
fn non_tech_faction_trigger_is_reported() {
    assert_problem(
        "UPDATE faction_transition SET trigger_tech_id=(SELECT id FROM def WHERE key='unit.citizen');",
        "faction_transition",
        &["nation.romans", "bloc.europe", "unit.citizen"],
    );
}

#[test]
fn unknown_enum_value_is_a_load_error() {
    let conn = seed_db();
    conn.execute_batch("PRAGMA ignore_check_constraints=ON; UPDATE entity_type SET class='unknown' WHERE id=(SELECT id FROM def WHERE key='unit.citizen');").unwrap();
    let citizen: i64 = conn
        .query_row("SELECT id FROM def WHERE key='unit.citizen'", [], |row| {
            row.get(0)
        })
        .unwrap();
    let error = Rules::load(&conn).unwrap_err();
    match error {
        RulesError::InvalidValue {
            table,
            row,
            column,
            value,
            ..
        } => {
            assert_eq!(table, "entity_type");
            assert_eq!(row, format!("id={citizen}"));
            assert_eq!(column, "class");
            assert_eq!(value, "unknown");
        }
        other => panic!("unexpected error: {other}"),
    }
}

#[test]
fn sparse_ids_and_optional_values_are_preserved() {
    let rules = tiny(
        "INSERT INTO et_supply VALUES (10,NULL); INSERT INTO et_node(entity_type_id,resource_id) VALUES (10,40);",
    );
    assert!(rules.definitions[0].is_none());
    assert_eq!(rules.definitions.len(), 42);
    assert_eq!(rules.def(DefId(10)).id, DefId(10));
    assert_eq!(
        rules.entity_types[&DefId(10)]
            .supply
            .as_ref()
            .unwrap()
            .stock,
        None
    );
    assert_eq!(
        rules.entity_types[&DefId(10)].node.as_ref().unwrap().amount,
        None
    );
    assert_eq!(rules.id_of("absent"), None);
}

#[test]
fn invalid_booleans_and_out_of_range_ids_are_rejected() {
    let conn = seed_db();
    conn.execute_batch("UPDATE et_movement SET packs=2;")
        .unwrap();
    assert!(matches!(
        Rules::load(&conn),
        Err(RulesError::InvalidValue { .. })
    ));
    let conn = seed_db();
    conn.execute_batch(
        "INSERT INTO def(id,kind,key,name) VALUES (-1,'tech','tech.negative','Negative');",
    )
    .unwrap();
    assert!(Rules::load(&conn).is_err());
}

#[test]
fn player_stat_ignores_conditions_and_entity_targets() {
    let rules = tiny(
        "INSERT INTO modifier(source_def_id,stat_key,op,value,condition,target_def_id) VALUES
        (20,'research_time','add',10,'',NULL),
        (20,'research_time','add',20,'garrisoned',NULL),
        (20,'research_time','add',40,'',10);",
    );
    assert_eq!(
        rules.player_stat("research_time", 100, &ActiveSources::from([DefId(20)])),
        110
    );
    assert_eq!(
        rules.modifiers_from(DefId(20))[1].condition,
        Condition::Garrisoned
    );
    assert_eq!(rules.modifiers_from(DefId(20))[0].op, ModifierOp::Add);
}

#[test]
fn display_name_prefers_own_alias_then_ancestor_then_default() {
    let rules = seed();
    let id = |key: &str| rules.id_of(key).unwrap();
    let (city, citizen) = (id("bld.city"), id("unit.citizen"));
    // An Avian flight calls the city "Roost" through its race.
    assert_eq!(rules.display_name(city, id("nation.highwind")), "Roost");
    assert_eq!(rules.display_name(city, id("race.avian")), "Roost");
    assert_eq!(
        rules.display_name(citizen, id("nation.ashscale")),
        "Hatchling"
    );
    // No alias anywhere up the chain: the definition's own name.
    assert_eq!(rules.display_name(city, id("nation.romans")), "City");
    // A faction's own alias wins over its race's.
    let rules = tiny("INSERT INTO def(id,kind,key,name) VALUES
        (50,'faction','race.test','Test race'),(52,'faction','nation.test','Test nation');
        INSERT INTO faction(id,kind,parent_id) VALUES (50,'race',NULL),(52,'nation',50);
        INSERT INTO faction_alias(def_id,faction_id,name) VALUES (10,50,'Race name'),(10,52,'Own name');");
    assert_eq!(rules.display_name(DefId(10), DefId(52)), "Own name");
    assert_eq!(rules.display_name(DefId(10), DefId(50)), "Race name");
    assert_eq!(rules.display_name(DefId(10), DefId(0)), "Test node");
}

#[test]
fn race_of_walks_to_the_race() {
    let rules = seed();
    let id = |key: &str| rules.id_of(key).unwrap();
    assert_eq!(rules.race_of(id("nation.romans")), id("race.human"));
    assert_eq!(rules.race_of(id("bloc.europe")), id("race.human"));
    assert_eq!(rules.race_of(id("nation.mirefang")), id("race.reptilian"));
    assert_eq!(rules.race_of(id("race.avian")), id("race.avian"));
}

#[test]
fn playable_start_factions_at_first_age_are_nations_and_groups_only() {
    let rules = seed();
    let first = rules
        .ages
        .values()
        .min_by_key(|age| (age.ordinal, age.id))
        .unwrap()
        .id;
    let start = rules.playable_start_factions(first);
    assert!(start.windows(2).all(|w| w[0] < w[1]));
    assert!(!start.is_empty());
    for f in &start {
        assert_eq!(rules.factions[f].kind, rom_rules::FactionKind::Nation);
    }
    let races: std::collections::BTreeSet<_> = start.iter().map(|f| rules.race_of(*f)).collect();
    assert_eq!(races.len(), 3);
    assert!(start.contains(&rules.id_of("nation.romans").unwrap()));
    assert!(!start.contains(&rules.id_of("bloc.europe").unwrap()));
    assert!(!start.contains(&rules.id_of("race.human").unwrap()));
}

#[test]
fn alias_on_a_faction_is_reported() {
    assert_problem(
        "INSERT INTO faction_alias(def_id,faction_id,name)
        SELECT a.id,b.id,'X' FROM def a,def b WHERE a.key='nation.romans' AND b.key='race.avian';",
        "faction_alias",
        &["nation.romans"],
    );
}

#[test]
fn universe_knobs_load_and_validate() {
    let rules = seed();
    assert_eq!(rules.validate(), vec![]);
    // Star, habitable, resource, and the celestial home's black hole and planet (task 76).
    assert_eq!(rules.body_kinds.len(), 5);
    let one = &rules.map_styles[&rules.id_of("map.one_world").unwrap()];
    assert!(
        one.shared_home,
        "Planet: every player on one planet (task 109)"
    );
    assert_eq!(
        (one.habitable_per_system_min, one.habitable_per_system_max),
        (1, 1)
    );
    let many = &rules.map_styles[&rules.id_of("map.many_worlds").unwrap()];
    assert_eq!((many.systems_min, many.systems_max), (10, 15));
    assert_eq!(
        (many.habitable_per_system_min, many.habitable_per_system_max),
        (1, 3)
    );
    assert_eq!(
        (
            many.resource_bodies_per_system_min,
            many.resource_bodies_per_system_max
        ),
        (3, 8)
    );
    assert_eq!(
        (many.planet_n_min, many.planet_n_median, many.planet_n_max),
        (128, 192, 256)
    );
    assert!(many.route_extra_pct > 0 && many.star_map_radius > 0);
    for style in [one, many] {
        for (key, pct) in [("ter.forest", 12), ("ter.mountain", 4)] {
            let row = rules.map_style_features[&style.id]
                .iter()
                .find(|row| row.feature_def_id == rules.id_of(key).unwrap())
                .unwrap();
            assert_eq!(row.coverage_pct, pct);
        }
        let bodies: Vec<_> = rules.map_style_features[&style.id]
            .iter()
            .filter(|row| row.region_kind == RegionKind::ResourceBody)
            .collect();
        assert!(bodies.len() >= 3);
        for row in bodies {
            let node = rules.entity_types[&row.feature_def_id]
                .node
                .as_ref()
                .unwrap();
            assert_eq!(node.claim_mode, ClaimMode::Presence);
            let tag = node.claim_tag_id.unwrap();
            assert_eq!(rules.tags[&tag].key, "starship");
        }
    }
    // Task 89, 109: the region each style takes, in the launchers' order (def.sort), and the
    // start placement option.
    let mut order: Vec<_> = rules.map_styles.keys().copied().collect();
    order.sort_by_key(|id| (rules.def(*id).sort, *id));
    let order: Vec<_> = order
        .iter()
        .map(|id| rules.def(*id).name.as_str())
        .collect();
    assert_eq!(
        order,
        ["Planet", "Solar", "Cluster", "Sector", "Quadrant", "Galaxy"]
    );
    for (key, region, dens) in [
        ("map.one_world", StarRegion::Single, (1, 1)),
        ("map.many_worlds", StarRegion::Nearest, (1, 1)),
        ("map.solar", StarRegion::Single, (1, 1)),
        ("map.sector", StarRegion::Wedge, (8, 6)),
        ("map.quadrant", StarRegion::Wedge, (8, 4)),
        ("map.galaxy", StarRegion::All, (1, 1)),
    ] {
        let style = &rules.map_styles[&rules.id_of(key).unwrap()];
        assert_eq!(style.star_region, region, "{key}");
        assert_eq!((style.region_min_den, style.region_max_den), dens, "{key}");
        assert_eq!(style.shared_home, key == "map.one_world", "{key}");
        assert_eq!(
            rules.map_style_features[&style.id].len(),
            rules.map_style_features[&many.id].len(),
            "{key}"
        );
    }
    assert_eq!(rules.def(many.id).name, "Cluster");
    assert_eq!(
        rules.match_options["start_placement"].default_value,
        "separate"
    );
    let choices: Vec<_> = rules.match_option_choices["start_placement"]
        .iter()
        .map(|c| c.value.as_str())
        .collect();
    assert_eq!(choices, ["separate", "together"]);
}

#[test]
fn bad_knob_range_is_reported() {
    assert_problem(
        "UPDATE map_style SET systems_min=5, systems_max=2
        WHERE id=(SELECT id FROM def WHERE key='map.many_worlds');",
        "systems_min 5",
        &["map.many_worlds"],
    );
    assert_problem(
        "UPDATE map_style SET resource_bodies_per_system_min=9
        WHERE id=(SELECT id FROM def WHERE key='map.one_world');",
        "resource_bodies_per_system",
        &["map.one_world"],
    );
    assert_problem(
        "UPDATE map_style SET planet_n_median=100, planet_n_min=150
        WHERE id=(SELECT id FROM def WHERE key='map.many_worlds');",
        "not in order",
        &["map.many_worlds"],
    );
    assert_problem(
        "UPDATE map_style SET planet_n_max=600
        WHERE id=(SELECT id FROM def WHERE key='map.many_worlds');",
        "planet_n_max 600 is outside 64..=512",
        &["map.many_worlds"],
    );
    assert_problem(
        "UPDATE map_style SET planet_n_min=32
        WHERE id=(SELECT id FROM def WHERE key='map.one_world');",
        "planet_n_min 32 is outside",
        &["map.one_world"],
    );
}

#[test]
fn coverage_pct_on_an_entity_feature_is_reported() {
    assert_problem(
        "UPDATE map_style_feature SET coverage_pct=24
        WHERE feature_def_id=(SELECT id FROM def WHERE key='node.relics');",
        "has coverage_pct set but is not a planet terrain feature",
        &["map.one_world", "node.relics"],
    );
}

#[test]
fn coverage_pct_on_a_space_feature_is_reported() {
    assert_problem(
        "UPDATE map_style_feature SET coverage_pct=24
        WHERE feature_def_id=(SELECT id FROM def WHERE key='ter.nebula');",
        "has coverage_pct set but is not a planet terrain feature",
        &["map.one_world", "ter.nebula"],
    );
}

#[test]
fn resource_body_feature_must_target_a_presence_node() {
    assert_problem(
        "INSERT INTO map_style_feature(map_style_id,feature_def_id,region_kind,pattern)
        SELECT s.id, n.id, 'resource_body', 'scattered' FROM def s, def n
        WHERE s.key='map.many_worlds' AND n.key='node.relics';",
        "is not a node with claim_mode presence",
        &["map.many_worlds", "node.relics"],
    );
    assert_problem(
        "INSERT INTO map_style_feature(map_style_id,feature_def_id,region_kind,pattern)
        SELECT s.id, n.id, 'resource_body', 'scattered' FROM def s, def n
        WHERE s.key='map.one_world' AND n.key='ter.forest';",
        "is not a node with claim_mode presence",
        &["map.one_world", "ter.forest"],
    );
}

#[test]
fn polar_and_start_latitude_knobs_load_and_validate() {
    let r = seed();
    let ice = r.id_of("ter.ice").unwrap();
    assert!(r.validate().is_empty());
    for style in r.map_styles.values() {
        assert_eq!(style.polar_cap_pct, 20);
        assert_eq!(style.start_latitude_max_mdeg, 60_000);
        assert_eq!(style.polar_terrain_id, Some(ice));
    }
    let t = &r.terrains[&ice];
    assert_eq!(t.layer, Layer::Ground);
    assert!(!t.buildable && !t.blocks_los);
    assert_eq!(
        r.materials[&t.material_id.unwrap()].params,
        "{\"base_colour\":\"#b3d3e8\"}"
    );
    let plain = r.id_of("ter.plain").unwrap();
    for class in r.movement_classes.values() {
        let rows = &r.movement_class_terrain;
        let crosses_plain = rows
            .get(&class.id)
            .into_iter()
            .flatten()
            .any(|row| row.terrain_id == plain);
        let speed = rows
            .get(&class.id)
            .into_iter()
            .flatten()
            .find(|row| row.terrain_id == ice)
            .map(|row| row.speed_pct);
        assert_eq!(speed, crosses_plain.then_some(50), "{}", class.key);
    }
    let db = seed_db();
    for (cap, latitude) in [(0, 0), (50, 90_000), (13, 42_000)] {
        db.execute(
            "UPDATE map_style SET polar_cap_pct=?1, start_latitude_max_mdeg=?2",
            [cap, latitude],
        )
        .unwrap();
        let r = Rules::load(&db).unwrap();
        assert!(r.validate().is_empty());
        for style in r.map_styles.values() {
            assert_eq!(
                (style.polar_cap_pct, style.start_latitude_max_mdeg),
                (cap, latitude)
            );
        }
    }
    db.execute_batch("UPDATE map_style SET polar_cap_pct=0, polar_terrain_id=NULL;")
        .unwrap();
    assert!(Rules::load(&db).unwrap().validate().is_empty());
    for value in [-1, 90_001] {
        assert_problem(
            &format!("UPDATE map_style SET start_latitude_max_mdeg={value};"),
            "start_latitude_max_mdeg",
            &["map.one_world"],
        );
    }
    assert_problem(
        "UPDATE map_style SET polar_terrain_id=NULL;",
        "polar_terrain_id is required",
        &["map.one_world"],
    );
    for key in ["ter.plain", "ter.forest", "ter.deep"] {
        assert_problem(
            &format!(
                "UPDATE map_style SET polar_terrain_id=(SELECT id FROM def WHERE key='{key}');"
            ),
            "polar_terrain_id must reference",
            &["map.one_world"],
        );
    }
}

#[test]
fn bad_polar_cap_pct_is_reported() {
    for value in [-1, 51] {
        assert_problem(
            &format!("UPDATE map_style SET polar_cap_pct={value};"),
            &format!("polar_cap_pct {value} is outside 0..=50"),
            &["map.one_world"],
        );
    }
}

#[test]
fn generated_seed_validates_with_no_problems() {
    assert_eq!(seed().validate(), vec![]);
}

#[test]
fn every_age_has_an_advance_tech() {
    use rom_rules::{TechEffectKind, TechKind};
    let r = seed();
    for age in r.ages.values().filter(|a| a.ordinal > 0) {
        let advances: Vec<_> = r
            .tech_effects
            .values()
            .flatten()
            .filter(|e| e.effect == TechEffectKind::SetAge && e.target_def_id == Some(age.id))
            .collect();
        assert_eq!(advances.len(), 1, "{}", r.key(age.id));
        assert_eq!(r.techs[&advances[0].tech_id].kind, TechKind::Age);
    }
}

#[test]
fn age_advance_needs_all_four_tracks() {
    let r = seed();
    for age in r.ages.values().filter(|a| a.ordinal > 0) {
        let advance = r
            .techs
            .values()
            .find(|t| t.kind == rom_rules::TechKind::Age && t.level == age.ordinal)
            .unwrap();
        let previous = r
            .ages
            .values()
            .find(|a| a.ordinal == age.ordinal - 1)
            .unwrap()
            .id;
        let tracks: Vec<_> = r
            .techs
            .values()
            .filter(|t| t.kind == rom_rules::TechKind::Track && t.level == age.ordinal)
            .collect();
        assert_eq!(tracks.len(), 4);
        let all: ActiveSources = std::iter::once(previous)
            .chain(tracks.iter().map(|t| t.id))
            .collect();
        assert!(r.is_unlocked(advance.id, &all, &Owned::new()));
        for missing in &tracks {
            let without: ActiveSources =
                all.iter().copied().filter(|id| *id != missing.id).collect();
            assert!(!r.is_unlocked(advance.id, &without, &Owned::new()));
        }
    }
}

#[test]
fn obsolete_when_successor_unlocked() {
    let r = seed();
    let old = r.id_of("unit.spearman").unwrap();
    let mut active = sources(&r, &["age.classical"]);
    assert!(!r.is_obsolete(old, &active, &Owned::new()));
    active.insert(r.id_of("tech.up.hoplite").unwrap());
    assert!(r.is_obsolete(old, &active, &Owned::new()));
}

/// Task 92: warship and starship classes coexist. With every research of the last age, no
/// class retires another: only a later member of the same class makes a ship obsolete.
#[test]
fn ship_classes_coexist() {
    let r = seed();
    let mut active = sources(&r, &["age.federation"]);
    active.extend(
        r.techs
            .keys()
            .filter(|t| r.key(**t).starts_with("tech.up."))
            .copied(),
    );
    let current = [
        "unit.hover_frigate",
        "unit.destroyer",
        "unit.dreadnought",
        "unit.drone_cruiser",
        "unit.corvette",
        "unit.space_frigate",
        "unit.space_cruiser",
        "unit.battleship",
    ];
    for key in current {
        let id = r.id_of(key).unwrap();
        assert!(!r.is_obsolete(id, &active, &Owned::new()), "{key}");
    }
    for key in ["unit.frigate", "unit.ironclad", "unit.missile_cruiser"] {
        assert!(
            r.is_obsolete(r.id_of(key).unwrap(), &active, &Owned::new()),
            "{key}"
        );
    }
    // In the modern age, the ironclad's and the dreadnought's research and the destroyer leave
    // the frigate in service.
    let modern = sources(
        &r,
        &[
            "age.modern",
            "tech.up.frigate",
            "tech.up.ship_of_the_line",
            "tech.up.ironclad",
            "tech.up.dreadnought",
        ],
    );
    let frigate = r.id_of("unit.frigate").unwrap();
    assert!(r.is_unlocked(frigate, &modern, &Owned::new()));
    assert!(!r.is_obsolete(frigate, &modern, &Owned::new()));
    // The four space classes are all in service from the abundance age, with the researches
    // the corvette and the cruiser wait for (task 214).
    let abundance = sources(
        &r,
        &["age.abundance", "tech.military.11", "tech.military.12"],
    );
    for key in &current[4..] {
        let id = r.id_of(key).unwrap();
        assert!(r.is_unlocked(id, &abundance, &Owned::new()), "{key}");
    }
}

/// Task 92: a building upgraded in place leaves the build menu once the research is done,
/// unless people work it (a gather site with worker slots).
#[test]
fn superseded_buildings_are_those_upgraded_and_unmanned() {
    let r = seed();
    let is = |building: &str, techs: &[&str]| {
        let active = sources(&r, techs);
        r.is_superseded_building(r.id_of(building).unwrap(), &active)
    };
    assert!(!is("bld.stable", &["age.industrial"]));
    assert!(is(
        "bld.stable",
        &["age.industrial", "tech.up.vehicle_plant"]
    ));
    assert!(is(
        "bld.siege_workshop",
        &["age.industrial", "tech.up.factory"]
    ));
    assert!(is("bld.tower", &["age.enlightenment", "tech.up.bastion"]));
    assert!(is("bld.fort", &["age.enlightenment", "tech.up.star_fort"]));
    for (site, upgrade) in [
        ("bld.farm", "tech.up.auto_farm"),
        ("bld.woodcutter_camp", "tech.up.auto_woodcutter_camp"),
        ("bld.mine", "tech.up.auto_mine"),
        ("bld.oil_well", "tech.up.auto_oil_well"),
        ("bld.university", "tech.up.auto_lab"),
    ] {
        assert!(!is(site, &["age.automation", upgrade]), "{site}");
    }
    // The successor itself stays on the menu.
    assert!(!is(
        "bld.vehicle_plant",
        &["age.industrial", "tech.up.vehicle_plant"]
    ));
}

#[test]
fn unreachable_item_is_reported() {
    assert_problem("INSERT INTO def(kind,key,name) VALUES ('tech','tech.unreachable','Unreachable');
        INSERT INTO tech(id,kind,research_ticks) VALUES(last_insert_rowid(),'upgrade',1);
        INSERT INTO production SELECT p.id,t.id,'research','',0,0 FROM def p,def t WHERE p.key='bld.library' AND t.key='tech.unreachable';
        INSERT INTO prerequisite SELECT t.id,r.id,0 FROM def t,def r WHERE t.key='tech.unreachable' AND r.key='res.food';",
        "unreachable item", &["tech.unreachable"]);
}

#[test]
fn every_line_has_one_first_step_and_continuous_ages() {
    let r = seed();
    let mut lines: std::collections::BTreeMap<&str, Vec<_>> = Default::default();
    for unit in r
        .entity_types
        .values()
        .filter(|e| e.class == rom_rules::EntityClass::Unit)
    {
        lines.entry(&unit.ui_group).or_default().push(unit);
    }
    // 27 since task 73 gave the survey ship a line of its own; 33 since task 92 made four
    // classes of the warships and four of the starships; 34 since task 119 added the rotorcraft;
    // 35 since task 120 added the drone operator; 36 since task 130 added the space probe; 37
    // since task 141 added the militia; 38 since task 167 added the sea transport; 42 since task
    // 215 added the space centre's three satellites and its deep space probe.
    assert_eq!(lines.len(), 42);
    for (line, steps) in lines {
        let roots: Vec<_> = steps
            .iter()
            .filter(|u| u.upgrades_from_id.is_none())
            .collect();
        assert_eq!(roots.len(), 1, "{line}");
        let mut current = roots[0].id;
        let mut visited = std::collections::BTreeSet::from([current]);
        loop {
            let next: Vec<_> = steps
                .iter()
                .filter(|u| u.upgrades_from_id == Some(current))
                .collect();
            assert!(next.len() <= 1, "branched {line}");
            let Some(next) = next.first() else {
                break;
            };
            let old_age = r.ages[&r.entity_types[&current].first_age_id.unwrap()].ordinal;
            let new_age = r.ages[&next.first_age_id.unwrap()].ordinal;
            assert!(new_age >= old_age, "{line}");
            assert!(visited.insert(next.id));
            current = next.id;
        }
        assert_eq!(visited.len(), steps.len(), "disconnected {line}");
    }
}

/// Task 141: workers name the first step of their militia line, and each militia step leads
/// back to the workers' line; a call-up into a builder is refused.
#[test]
fn loads_the_call_up_and_refuses_a_militia_that_builds() {
    let r = seed();
    let id = |key: &str| r.id_of(key).unwrap();
    for worker in ["unit.citizen", "unit.worker_drone"] {
        let call_up = r.entity_types[&id(worker)].call_up.as_ref().unwrap();
        assert_eq!(call_up.militia_type_id, id("unit.militia_ancient"));
    }
    for militia in [
        "unit.militia_ancient",
        "unit.militia_industrial",
        "unit.militia_abundance",
    ] {
        assert_eq!(r.militia_worker(id(militia)), Some(id("unit.citizen")));
    }
    assert_eq!(r.militia_worker(id("unit.citizen")), None);
    assert_eq!(r.militia_worker(id("unit.spearman")), None);
    assert!(r.validate().is_empty());
    let conn = seed_db();
    conn.execute_batch(
        "INSERT INTO et_builder(entity_type_id) SELECT id FROM def WHERE key='unit.militia_ancient';",
    )
    .unwrap();
    let r = Rules::load(&conn).unwrap();
    assert!(
        r.validate()
            .iter()
            .any(|p| p.message.contains("call-up of")),
        "{:?}",
        r.validate()
    );
}

#[test]
fn loads_keeper_and_carry_mode() {
    let r = seed();
    let temple = &r.entity_types[&r.id_of("bld.temple").unwrap()];
    assert_eq!(temple.keeper.as_ref().unwrap().capacity, 5);
    let node = r.entity_types[&r.id_of("node.relics").unwrap()]
        .node
        .as_ref()
        .unwrap();
    assert_eq!(node.claim_mode, ClaimMode::Carry);
    assert!(node.claim_tag_id.is_some());
}

#[test]
fn rejects_carry_without_tag_and_nonpositive_keeper() {
    let conn = seed_db();
    conn.execute_batch("UPDATE et_node SET claim_tag_id=NULL WHERE claim_mode='carry'; UPDATE et_keeper SET capacity=0;").unwrap();
    let r = Rules::load(&conn).unwrap();
    let problems = r.validate();
    assert!(
        problems
            .iter()
            .any(|p| p.to_string().contains("requires claim_tag_id"))
    );
    assert!(
        problems
            .iter()
            .any(|p| p.to_string().contains("capacity must be positive"))
    );
}

#[test]
fn age_view_range_loads() {
    let rules = seed();
    let range = |key: &str| rules.ages[&rules.id_of(key).unwrap()].view_range;
    assert_eq!(range("age.ancient"), 30_000);
    assert_eq!(range("age.information"), 78_000);
    assert_eq!(range("age.automation"), 110_000);
    assert_eq!(range("age.fusion"), 0);
    assert_eq!(range("age.galactic"), 0);
    assert_eq!(range("age.federation"), 0);
    // The range widens with every age until the whole globe is allowed.
    let mut by_ordinal: Vec<_> = rules.ages.values().collect();
    by_ordinal.sort_by_key(|a| a.ordinal);
    let limited: Vec<i64> = by_ordinal
        .iter()
        .map(|a| a.view_range)
        .take_while(|r| *r > 0)
        .collect();
    assert!(limited.windows(2).all(|w| w[0] < w[1]));
}

const MESHES: &str = "
    INSERT INTO def(id,kind,key,name) VALUES
        (50,'mesh','mesh.a','A'), (51,'mesh','mesh.b','B'), (52,'mesh','mesh.c','C');
    INSERT INTO mesh(id,generator) VALUES (50,'composed'),(51,'composed'),(52,'composed');
";

fn load_meshes(extra: &str) -> Result<Rules, RulesError> {
    let conn = build_rules_db(SCHEMA, &format!("{TINY}\n{MESHES}\n{extra}")).unwrap();
    Rules::load(&conn)
}

#[test]
fn mesh_parts_load_by_mesh_in_id_order() {
    let rules = load_meshes(
        r#"INSERT INTO mesh_part(id,mesh_id,name,shape,team,params) VALUES
            (3,50,'roof','gable_roof',1,'{"pitch":40}'),
            (1,50,'body','box',0,'{"w":2}'),
            (2,51,'house','include',0,'{"mesh":"mesh.a","x":1}');"#,
    )
    .unwrap();
    let a = &rules.mesh_parts[&DefId(50)];
    assert_eq!(
        a.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
        ["body", "roof"]
    );
    assert!(a[1].team && !a[0].team);
    assert_eq!(a[0].include, None);
    assert_eq!(rules.mesh_parts[&DefId(51)][0].include, Some(DefId(50)));
}

#[test]
fn duplicate_part_names_are_rejected() {
    // The schema forbids them; a database built without that constraint is still refused.
    let conn = build_rules_db(SCHEMA, &format!("{TINY}\n{MESHES}")).unwrap();
    conn.execute_batch(
        r#"DROP TABLE mesh_part;
           CREATE TABLE mesh_part (id INTEGER PRIMARY KEY, mesh_id INTEGER NOT NULL,
             name TEXT NOT NULL, shape TEXT NOT NULL, material_id INTEGER,
             team INTEGER NOT NULL DEFAULT 0, attach TEXT NOT NULL DEFAULT '',
             params TEXT NOT NULL DEFAULT '{}');
           INSERT INTO mesh_part(mesh_id,name,shape) VALUES (50,'wall','box'),(50,'wall','box');"#,
    )
    .unwrap();
    assert!(matches!(
        Rules::load(&conn),
        Err(RulesError::DuplicatePart { name, .. }) if name == "wall"
    ));
    let duplicate = build_rules_db(
        SCHEMA,
        &format!(
            "{TINY}\n{MESHES}\nINSERT INTO mesh_part(mesh_id,name,shape) VALUES (50,'w','box'),(50,'w','box');"
        ),
    );
    assert!(duplicate.is_err());
}

#[test]
fn include_cycles_are_rejected() {
    let Err(error) = load_meshes(
        r#"INSERT INTO mesh_part(mesh_id,name,shape,params) VALUES
            (50,'b','include','{"mesh":"mesh.b"}'),
            (51,'c','include','{"mesh":"mesh.c"}'),
            (52,'a','include','{"mesh":"mesh.a"}');"#,
    ) else {
        panic!("a cycle loads");
    };
    assert!(
        matches!(&error, RulesError::IncludeCycle(chain) if chain.contains("mesh.a -> mesh.b -> mesh.c -> mesh.a")),
        "{error}"
    );
    let itself = load_meshes(
        r#"INSERT INTO mesh_part(mesh_id,name,shape,params) VALUES (50,'me','include','{"mesh":"mesh.a"}');"#,
    );
    assert!(matches!(itself, Err(RulesError::IncludeCycle(_))));
    // A shared sub-assembly included twice is not a cycle; an include naming nothing is refused.
    assert!(load_meshes(
        r#"INSERT INTO mesh_part(mesh_id,name,shape,params) VALUES
            (50,'one','include','{"mesh":"mesh.c"}'), (50,'two','include','{"mesh":"mesh.c"}'),
            (51,'three','include','{"mesh":"mesh.c"}'), (51,'four','include','{"mesh":"mesh.a"}');"#,
    )
    .is_ok());
    assert!(matches!(
        load_meshes(
            r#"INSERT INTO mesh_part(mesh_id,name,shape,params) VALUES (50,'x','include','{"mesh":"mesh.none"}');"#
        ),
        Err(RulesError::InvalidValue { .. })
    ));
}

#[test]
fn handicaps_are_granted_never_researched_and_match_the_difficulty() {
    let rules = seed();
    let toughest = &rules.ai_difficulties["toughest"];
    let handicap = toughest.handicap_tech_id.expect("toughest has a handicap");
    assert_eq!(rules.techs[&handicap].kind, TechKind::Handicap);
    assert!(!rules.production_by_product.contains_key(&handicap));
    assert!(
        rules
            .modifiers_from(handicap)
            .iter()
            .all(|m| m.stat_key.starts_with("income.") && m.value == toughest.income_bonus_pct)
    );
    let key = "tech.handicap.income_25";
    assert_problem(
        "INSERT INTO production(producer_type_id,mode,product_def_id)
         SELECT p.id,'research',t.id FROM def p, def t WHERE p.key='bld.library' AND t.key='tech.handicap.income_25';",
        "has a production row",
        &[key],
    );
    assert_problem(
        "INSERT INTO prerequisite SELECT a.id,b.id,0 FROM def a,def b
         WHERE a.key='unit.priest' AND b.key='tech.handicap.income_25';",
        "requires handicap",
        &["unit.priest", key],
    );
    assert_problem(
        "UPDATE ai_difficulty SET income_bonus_pct=30 WHERE key='toughest';",
        "differ from income_bonus_pct",
        &["toughest", key],
    );
    assert_problem(
        "UPDATE ai_difficulty SET income_bonus_pct=10 WHERE key='tough';",
        "without handicap_tech_id",
        &["tough"],
    );
    assert_problem(
        "UPDATE ai_difficulty SET handicap_tech_id=(SELECT id FROM def WHERE key='tech.religion') WHERE key='toughest';",
        "is not a handicap",
        &["toughest", "tech.religion"],
    );
}

#[test]
fn loads_the_market_and_rejects_a_tradeable_currency() {
    let r = seed();
    let market = r.entity_types[&r.id_of("bld.market").unwrap()]
        .market
        .as_ref()
        .unwrap();
    let wealth = r.id_of("res.wealth").unwrap();
    assert_eq!(market.currency_id, wealth);
    assert!(!r.resources[&wealth].tradeable);
    assert_eq!(
        r.resources[&r.id_of("res.metal").unwrap()].market_base_price,
        130
    );
    let conn = seed_db();
    conn.execute_batch(
        "UPDATE resource SET tradeable=1 WHERE id=(SELECT id FROM def WHERE key='res.wealth');",
    )
    .unwrap();
    let problems = Rules::load(&conn).unwrap().validate();
    assert!(
        problems
            .iter()
            .any(|p| p.message.contains("market") && p.message.contains("not tradeable")),
        "{problems:?}"
    );
}

/// Task 214 (owner, 2026-12-06): survey ships first, then corvettes, then frigates. The
/// Spacefaring age (key `age.starfaring`) brings the survey ship, and the corvette behind that
/// age's military research; the Starfaring age (key `age.expansion`) the space frigate, and the
/// space cruiser behind that age's military research, with the orbital craft and the carrier;
/// the battleship stays in Abundance. The Fusion age keeps the transport and the ground battery
/// for its own star system.
#[test]
fn space_ships_come_in_their_order() {
    let rules = seed();
    let id = |key: &str| rules.id_of(key).unwrap();
    let owned = Owned::new();
    let unlocked =
        |key: &str, active: &[&str]| rules.is_unlocked(id(key), &sources(&rules, active), &owned);
    let ships = [
        "unit.survey_ship",
        "unit.corvette",
        "unit.space_frigate",
        "unit.space_cruiser",
        "unit.battleship",
    ];
    for key in ships {
        assert!(!unlocked(key, &["age.fusion"]), "{key} in the fusion age");
    }
    for key in ["unit.transport_ship", "bld.ground_battery"] {
        assert!(unlocked(key, &["age.fusion"]), "{key}");
    }
    let spacefaring = ["age.starfaring"];
    assert!(unlocked("unit.survey_ship", &spacefaring));
    assert!(!unlocked("unit.corvette", &spacefaring));
    assert!(unlocked(
        "unit.corvette",
        &["age.starfaring", "tech.military.11"]
    ));
    assert!(!unlocked(
        "unit.space_frigate",
        &["age.starfaring", "tech.military.11"]
    ));
    let starfaring = ["age.expansion", "tech.military.11"];
    assert!(unlocked("unit.space_frigate", &starfaring));
    assert!(!unlocked("unit.space_cruiser", &starfaring));
    assert!(unlocked(
        "unit.space_cruiser",
        &["age.expansion", "tech.military.11", "tech.military.12"]
    ));
    assert!(!unlocked(
        "unit.battleship",
        &["age.expansion", "tech.military.11", "tech.military.12"]
    ));
    assert!(unlocked("unit.battleship", &["age.abundance"]));
    // The orbital craft and their carrier come with the frigate, whose point defence answers
    // them.
    for key in [
        "unit.orbital_fighter",
        "unit.orbital_bomber",
        "unit.carrier",
    ] {
        assert!(
            !unlocked(key, &["age.starfaring", "tech.military.11"]),
            "{key}"
        );
        assert!(unlocked(key, &["age.expansion"]), "{key}");
    }
    // The research each waits for is one of its own age.
    for (ship, research, age) in [
        ("unit.corvette", "tech.military.11", "age.starfaring"),
        ("unit.space_cruiser", "tech.military.12", "age.expansion"),
    ] {
        assert!(
            rules.prerequisites[&id(research)]
                .iter()
                .any(|p| p.requires_def_id == id(age)),
            "{ship}: {research} needs {age}"
        );
    }
}

/// Task 146: the nuclear reactor brings energy (from the freedom age since task 214) and becomes
/// the fusion plant through the advance to the fusion age; the information age is shown as
/// Freedom.
#[test]
fn the_reactor_becomes_the_fusion_plant_at_the_fusion_age() {
    let rules = seed();
    assert!(rules.validate().is_empty());
    let id = |key: &str| rules.id_of(key).unwrap();
    let (reactor, plant) = (id("bld.nuclear_reactor"), id("bld.fusion_plant"));
    let energy = id("res.energy");
    assert_eq!(
        rules.resources[&energy].first_age_id,
        Some(id("age.information"))
    );
    let site = |def| rules.entity_types[&def].gather_site.as_ref().unwrap();
    assert_eq!(site(reactor).resource_id, energy);
    assert!(site(reactor).slots_max == 0 && site(reactor).self_income > 0);
    assert!(site(reactor).self_income < site(plant).self_income);
    assert_eq!(
        rules.entity_types[&reactor].footprint_w,
        rules.entity_types[&plant].footprint_w
    );
    assert_eq!(rules.entity_types[&plant].upgrades_from_id, Some(reactor));
    // Buildable in the freedom age with that age's science research, not before (task 214).
    let owned = Owned::new();
    let freedom = sources(&rules, &["age.information", "tech.science.8"]);
    assert!(rules.is_unlocked(reactor, &freedom, &owned));
    assert!(!rules.is_unlocked(reactor, &sources(&rules, &["age.information"]), &owned));
    assert!(!rules.is_unlocked(
        reactor,
        &sources(&rules, &["age.modern", "tech.science.8"]),
        &owned
    ));
    assert!(!rules.is_superseded_building(reactor, &freedom));
    // It lives through the freedom and automation ages.
    let automation = sources(&rules, &["age.automation", "tech.science.8"]);
    assert!(rules.is_unlocked(reactor, &automation, &owned));
    assert!(!rules.is_superseded_building(reactor, &automation));
    // The advance to the fusion age changes it into the fusion plant and takes it off the menu.
    let advance = id("tech.age.fusion");
    assert!(rules.tech_effects[&advance].iter().any(|e| {
        e.effect == rom_rules::TechEffectKind::UpgradeType
            && e.from_def_id == Some(reactor)
            && e.target_def_id == Some(plant)
    }));
    let fusion = sources(
        &rules,
        &[
            "age.fusion",
            "tech.age.fusion",
            "tech.science.8",
            "tech.science.9",
        ],
    );
    assert!(rules.is_superseded_building(reactor, &fusion));
    assert!(rules.is_unlocked(plant, &fusion, &owned));
    assert_eq!(rules.def(id("age.information")).name, "Freedom Age");
    assert_eq!(
        rules.def(id("tech.age.information")).name,
        "Advance to Freedom"
    );
}

/// Least distance between two stars on the map (task 161, `MIN_SPACING` in `db/content/stars.py`).
const STAR_SPACING: i64 = 60;

/// A Bayer designation without its component number ("Alpha2 Centauri" -> "Alpha Centauri"); a
/// bare letter is its own base. None for Flamsteed, HR and GJ numbers.
fn component_base(designation: &str) -> Option<String> {
    let (letter, rest) = designation.split_once(' ')?;
    let letter = letter.trim_end_matches(|c: char| c.is_ascii_digit());
    let mut chars = letter.chars();
    let first = chars.next()?;
    (first.is_ascii_uppercase() && chars.as_str().chars().all(|c| c.is_ascii_lowercase()))
        .then(|| format!("{letter} {rest}"))
}

/// The map position the catalogue values give before curation: `100 sqrt(ly)` along the true
/// direction (`position()` in `db/content/stars.py`).
fn catalogue_position(star: &rom_rules::Star) -> [f64; 3] {
    let r = 100.0 * (star.dist_cly as f64 / 100.0).sqrt();
    let (ra, dec) = (
        (star.ra_mdeg as f64 / 1000.0).to_radians(),
        (star.dec_mdeg as f64 / 1000.0).to_radians(),
    );
    [
        r * dec.cos() * ra.cos(),
        r * dec.cos() * ra.sin(),
        r * dec.sin(),
    ]
}

#[test]
fn star_catalogue_is_curated() {
    let rules = seed();
    let stars: Vec<_> = rules.stars.values().collect();
    assert_eq!(stars.len(), 740, "745 catalogue rows, 5 merged");
    // No two star systems on top of each other.
    for (i, a) in stars.iter().enumerate() {
        for b in &stars[i + 1..] {
            let d2 = (a.x - b.x).pow(2) + (a.y - b.y).pow(2) + (a.z - b.z).pow(2);
            assert!(
                d2 >= STAR_SPACING * STAR_SPACING,
                "{} and {} are {} apart",
                a.name,
                b.name,
                (d2 as f64).sqrt()
            );
        }
    }
    // One system per physical star: no shared name, and the components of one multiple
    // ("Alpha1 Centauri", "Alpha2 Centauri") left apart only when the catalogue places them at
    // least the spacing apart.
    let names: std::collections::BTreeSet<_> = stars.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names.len(), stars.len());
    for (i, a) in stars.iter().enumerate() {
        for b in &stars[i + 1..] {
            let (Some(base_a), Some(base_b)) = (
                component_base(&a.designation),
                component_base(&b.designation),
            ) else {
                continue;
            };
            if base_a != base_b {
                continue;
            }
            let (p, q) = (catalogue_position(a), catalogue_position(b));
            let d = (0..3).map(|k| (p[k] - q[k]).powi(2)).sum::<f64>().sqrt();
            assert!(
                d >= STAR_SPACING as f64 - 1.0,
                "{} and {} ({d:.1} apart) are one system",
                a.designation,
                b.designation
            );
        }
    }
    for kept in ["Alpha Centauri", "Secunda Hyadum", "Delta Gruis"] {
        assert!(names.contains(kept), "{kept}");
    }
    for dropped in [
        "Alpha2 Centauri",
        "Proxima Centauri",
        "Delta3 Tauri",
        "Theta1 Tauri",
        "Delta2 Gruis",
    ] {
        assert!(!names.contains(dropped), "{dropped}");
    }
    // Proxima Centauri, a known companion, is one system with Alpha Centauri, which keeps its
    // catalogue place.
    let alpha = stars.iter().find(|s| s.name == "Alpha Centauri").unwrap();
    let p = catalogue_position(alpha);
    assert_eq!(
        (alpha.x, alpha.y, alpha.z),
        (
            p[0].round() as i64,
            p[1].round() as i64,
            p[2].round() as i64
        )
    );
    assert!(
        stars.iter().all(|s| s.hip != 70890),
        "Proxima Centauri has no row"
    );
    // Every figure line joins two different stars of the catalogue.
    assert!(!rules.constellation_lines.is_empty());
    for line in &rules.constellation_lines {
        assert!(line.star_a < line.star_b, "{line:?}");
        for star in [line.star_a, line.star_b] {
            assert!(rules.stars.contains_key(&star), "{line:?}");
        }
    }
}

/// The galactic frame's axes (toward longitude 0, toward 90 degrees, to the north galactic pole)
/// in the map's equatorial frame, from the constants of `galactic_longitude()` in
/// `db/content/stars.py`.
fn galactic_basis() -> [[f64; 3]; 3] {
    let (ra, dec) = (192.859_f64.to_radians(), 27.128_f64.to_radians());
    let z = [dec.cos() * ra.cos(), dec.cos() * ra.sin(), dec.sin()];
    let mut p = [-z[2] * z[0], -z[2] * z[1], 1.0 - z[2] * z[2]];
    let norm = p.iter().map(|c| c * c).sum::<f64>().sqrt();
    p = p.map(|c| c / norm);
    let cross = |a: [f64; 3], b: [f64; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let q = cross(z, p);
    let t = 122.932_f64.to_radians();
    let x = [0, 1, 2].map(|k| t.cos() * p[k] - t.sin() * q[k]);
    [x, cross(z, x), z]
}

/// The clusters of the catalogue's stars by steps 1 to 3 of `cluster()` in `db/content/stars.py`
/// (integer arithmetic throughout): each cluster as its stars' Hipparcos numbers, ascending.
fn clusters_by_rule(rules: &Rules) -> std::collections::BTreeSet<Vec<u32>> {
    use std::collections::BTreeMap;
    let pos: BTreeMap<u32, [i64; 3]> = rules
        .stars
        .values()
        .map(|s| (s.hip, [s.x, s.y, s.z]))
        .collect();
    let hips: Vec<u32> = pos.keys().copied().collect();
    let radius: BTreeMap<u32, i64> = pos
        .iter()
        .map(|(&h, p)| {
            (
                h,
                (p.iter().map(|c| c * c).sum::<i64>() as u64).isqrt() as i64,
            )
        })
        .collect();
    let d2 = |a: u32, b: u32| {
        (0..3)
            .map(|k| (pos[&a][k] - pos[&b][k]).pow(2))
            .sum::<i64>()
    };
    let bound = |a: u32, b: u32| 150 + 10 * radius[&a].min(radius[&b]) / 100;
    let spread2 = |ms: &[u32]| {
        let mut most = 0;
        for (i, &a) in ms.iter().enumerate() {
            for &b in &ms[i + 1..] {
                most = most.max(d2(a, b));
            }
        }
        most
    };
    let mut owner: BTreeMap<u32, u32> = hips.iter().map(|&h| (h, h)).collect();
    let mut members: BTreeMap<u32, Vec<u32>> = hips.iter().map(|&h| (h, vec![h])).collect();
    fn join(owner: &mut BTreeMap<u32, u32>, members: &mut BTreeMap<u32, Vec<u32>>, a: u32, b: u32) {
        let (keep, drop) = (a.min(b), a.max(b));
        let moved = members.remove(&drop).unwrap_or_default();
        for &h in &moved {
            owner.insert(h, keep);
        }
        let all = members.entry(keep).or_default();
        all.extend(moved);
        all.sort_unstable();
    }
    let mut pairs = Vec::new();
    for (i, &a) in hips.iter().enumerate() {
        for &b in &hips[i + 1..] {
            if d2(a, b) <= bound(a, b).pow(2) {
                pairs.push((d2(a, b), a, b));
            }
        }
    }
    pairs.sort_unstable();
    for (_, a, b) in pairs {
        let (x, y) = (owner[&a], owner[&b]);
        if x == y || members[&x].len() + members[&y].len() > 7 {
            continue;
        }
        let both: Vec<u32> = members[&x].iter().chain(&members[&y]).copied().collect();
        if spread2(&both) > (2 * bound(a, b)).pow(2) {
            continue;
        }
        join(&mut owner, &mut members, x, y);
    }
    let mut changed = true;
    while changed {
        changed = false;
        let keys: Vec<u32> = members.keys().copied().collect();
        for c in keys {
            if !members.contains_key(&c) || members[&c].len() >= 3 {
                continue;
            }
            let mut best: Option<(i64, u32)> = None;
            for (&o, others) in &members {
                if o == c || others.len() + members[&c].len() > 7 {
                    continue;
                }
                let mut near = (i64::MAX, 0, 0);
                for &a in &members[&c] {
                    for &b in others {
                        near = near.min((d2(a, b), a, b));
                    }
                }
                if near.0 <= (2 * bound(near.1, near.2)).pow(2)
                    && best.is_none_or(|best| (near.0, o) < best)
                {
                    best = Some((near.0, o));
                }
            }
            if let Some((_, o)) = best {
                join(&mut owner, &mut members, c, o);
                changed = true;
            }
        }
    }
    let keys: Vec<u32> = members.keys().copied().collect();
    for c in keys {
        if members.get(&c).is_none_or(|m| m.len() != 2) {
            continue;
        }
        let mut near: Option<(i64, u32)> = None;
        for &a in &members[&c] {
            for &b in &hips {
                if owner[&b] != c && members[&owner[&b]].len() > 3 {
                    near = Some(near.map_or((d2(a, b), b), |n| n.min((d2(a, b), b))));
                }
            }
        }
        if let Some((_, star)) = near {
            let old = owner[&star];
            let rest: Vec<u32> = members.remove(&old).unwrap_or_default();
            let rest: Vec<u32> = rest.into_iter().filter(|&h| h != star).collect();
            let head = rest[0];
            for &h in &rest {
                owner.insert(h, head);
            }
            members.insert(head, rest);
            owner.insert(star, c);
            let mut grown = members.remove(&c).unwrap_or_default();
            grown.push(star);
            grown.sort_unstable();
            for &h in &grown {
                owner.insert(h, grown[0]);
            }
            members.insert(grown[0], grown);
        }
    }
    members.into_values().collect()
}

/// Task 162: every star belongs to one cluster of three to seven stars, or stands alone when no
/// other star lies within twice its link bound; the clusters are the ones the generator's rule
/// gives (it is deterministic); they are named after real stars or traditional cluster names;
/// and no two overlap on the galactic disk.
#[test]
fn stars_are_grouped_into_clusters_that_stand_apart_on_the_disk() {
    use std::collections::{BTreeMap, BTreeSet};
    let rules = seed();
    assert_eq!(rules.star_clusters.len(), 160);
    let mut members: BTreeMap<u32, Vec<&rom_rules::Star>> = BTreeMap::new();
    for star in rules.stars.values() {
        assert!(
            rules.star_clusters.contains_key(&star.cluster_id),
            "{}",
            star.name
        );
        members.entry(star.cluster_id).or_default().push(star);
    }
    assert_eq!(members.len(), rules.star_clusters.len(), "no empty cluster");
    let stored: BTreeSet<Vec<u32>> = members
        .values()
        .map(|ms| {
            let mut hips: Vec<u32> = ms.iter().map(|s| s.hip).collect();
            hips.sort_unstable();
            hips
        })
        .collect();
    assert_eq!(stored, clusters_by_rule(&rules), "the clustering rule");
    let mut sizes = BTreeMap::new();
    for (id, ms) in &members {
        assert!(
            ms.len() == 1 || (3..=7).contains(&ms.len()),
            "cluster {id}: {}",
            ms.len()
        );
        *sizes.entry(ms.len()).or_insert(0) += 1;
        let name = &rules.star_clusters[id].name;
        let named_after_a_member = ms.iter().any(|s| *name == format!("{} group", s.name));
        assert!(
            named_after_a_member || ["Pleiades", "Hyades"].contains(&name.as_str()),
            "{name}"
        );
    }
    assert_eq!(
        sizes,
        BTreeMap::from([(1, 13), (3, 40), (4, 23), (5, 21), (6, 31), (7, 32)])
    );
    // A single star has no other star within twice its link bound.
    let all: Vec<&rom_rules::Star> = rules.stars.values().collect();
    let radius = |s: &rom_rules::Star| ((s.x * s.x + s.y * s.y + s.z * s.z) as u64).isqrt() as i64;
    for ms in members.values().filter(|ms| ms.len() == 1) {
        let a = ms[0];
        for b in all.iter().filter(|b| b.id != a.id) {
            let bound = 150 + 10 * radius(a).min(radius(b)) / 100;
            let d2 = (a.x - b.x).pow(2) + (a.y - b.y).pow(2) + (a.z - b.z).pow(2);
            assert!(d2 > (2 * bound).pow(2), "{} and {}", a.name, b.name);
        }
    }
    // Footprints on the disk: the members' offsets from the centre, flattened onto the galactic
    // plane, at 20 percent, plus 25 map units of room. No two overlap (a unit of rounding).
    let basis = galactic_basis();
    let room: BTreeMap<u32, f64> = members
        .iter()
        .map(|(&id, ms)| {
            let n = ms.len() as f64;
            let centre = [
                ms.iter().map(|s| s.x as f64).sum::<f64>() / n,
                ms.iter().map(|s| s.y as f64).sum::<f64>() / n,
                ms.iter().map(|s| s.z as f64).sum::<f64>() / n,
            ];
            let flat = ms
                .iter()
                .map(|s| {
                    let off = [
                        s.x as f64 - centre[0],
                        s.y as f64 - centre[1],
                        s.z as f64 - centre[2],
                    ];
                    let along = |axis: [f64; 3]| (0..3).map(|k| off[k] * axis[k]).sum::<f64>();
                    along(basis[0]).hypot(along(basis[1]))
                })
                .fold(0.0, f64::max);
            (id, (0.2 * flat).ceil() + 25.0)
        })
        .collect();
    let clusters: Vec<&rom_rules::StarCluster> = rules.star_clusters.values().collect();
    for (i, a) in clusters.iter().enumerate() {
        for b in &clusters[i + 1..] {
            let d = ((a.x - b.x) as f64).hypot((a.y - b.y) as f64);
            assert!(
                d + 1.5 >= room[&a.id] + room[&b.id],
                "{} and {} overlap: {d:.0} apart",
                a.name,
                b.name
            );
        }
    }
}

/// Task 164: the Galactic Federation (age 14) follows the Age of Galactic War (13) as the last
/// age, like it in era, map scale, view and colonisation. Its advance at the library needs age 13
/// and the four track levels of age 14, which exist, each after the level before it; the
/// ascension needs the last age.
#[test]
fn the_galactic_federation_follows_the_galactic_war() {
    let r = seed();
    let id = |key: &str| r.id_of(key).unwrap();
    let (war, federation) = (id("age.galactic"), id("age.federation"));
    assert_eq!(r.def(war).name, "Age of Galactic War");
    assert_eq!(r.def(federation).name, "Galactic Federation");
    let (a13, a14) = (&r.ages[&war], &r.ages[&federation]);
    assert_eq!((a13.ordinal, a14.ordinal), (13, 14));
    assert_eq!(r.ages.values().map(|a| a.ordinal).max(), Some(a14.ordinal));
    assert_eq!(
        (
            a14.era,
            &a14.map_scale,
            a14.view_range,
            a14.free_colonisation
        ),
        (
            a13.era,
            &a13.map_scale,
            a13.view_range,
            a13.free_colonisation
        )
    );
    let needs = |tech: DefId| -> Vec<(DefId, i64)> {
        r.prerequisites[&tech]
            .iter()
            .map(|p| (p.requires_def_id, p.alt_group))
            .collect()
    };
    let advance = id("tech.age.federation");
    assert_eq!(r.def(advance).name, "Advance to Galactic Federation");
    assert_eq!(
        r.def(id("tech.age.galactic")).name,
        "Advance to Galactic War"
    );
    assert_eq!(r.techs[&advance].kind, TechKind::Age);
    assert!(
        r.tech_effects[&advance]
            .iter()
            .any(|e| e.effect == TechEffectKind::SetAge && e.target_def_id == Some(federation))
    );
    let mut expected = vec![(war, 0)];
    for (group, (track, name)) in [
        ("military", "Collective Security"),
        ("civic", "Federal Compact"),
        ("commerce", "Common Market"),
        ("science", "Cosmic Engineering"),
    ]
    .into_iter()
    .enumerate()
    {
        let level = id(&format!("tech.{track}.14"));
        assert_eq!(r.def(level).name, name);
        let tech = &r.techs[&level];
        assert_eq!(
            (tech.kind, tech.track.as_str(), tech.level),
            (TechKind::Track, track, 14)
        );
        assert_eq!(
            needs(level),
            [(war, 0), (id(&format!("tech.{track}.13")), 1)]
        );
        assert!(!r.modifiers[&level].is_empty(), "{track} 14 has its bonus");
        expected.push((level, group as i64 + 1));
    }
    assert_eq!(needs(advance), expected);
    assert_eq!(needs(id("tech.ascension")), [(federation, 0)]);
    assert!(r.ascension_requirements().contains(&advance));
}

/// Task 163: the galactic tier (rank 3) follows the interstellar one; the Starfaring Age jumps
/// within a star cluster, the Age of Abundance first between clusters, and every later age keeps
/// that reach. Found by rank, never by key.
#[test]
fn the_galactic_tier_opens_with_the_age_of_abundance() {
    let r = seed();
    let ranks: Vec<i64> = {
        let mut v: Vec<i64> = r.map_scales.values().map(|s| s.rank).collect();
        v.sort_unstable();
        v
    };
    assert_eq!(ranks, [0, 1, 2, 3]);
    let first = |rank: i64| r.first_age_of_rank(rank).map(|a| r.def(a.id).name.clone());
    assert_eq!(
        first(rom_rules::JUMP_RANK).as_deref(),
        Some("Starfaring Age")
    );
    assert_eq!(
        first(rom_rules::CLUSTER_JUMP_RANK).as_deref(),
        Some("Age of Abundance")
    );
    let galactic = r.first_age_of_rank(rom_rules::CLUSTER_JUMP_RANK).unwrap();
    for age in r.ages.values() {
        let rank = r.age_rank(age.id).unwrap();
        assert_eq!(
            rank >= rom_rules::CLUSTER_JUMP_RANK,
            age.ordinal >= galactic.ordinal,
            "{}",
            r.def(age.id).name
        );
    }
    assert_eq!(r.age_rank(DefId(u32::MAX)), None);
}

/// Task 172: which buildings may stand in the forest is derived from what their lines train.
#[test]
fn cover_terrain_follows_what_a_building_trains() {
    let rules = seed();
    let id = |key: &str| rules.id_of(key).unwrap();
    let forest = id("ter.forest");
    assert_eq!(rules.cover_terrain_ids(), [forest].into_iter().collect());
    assert!(rules.is_cover(forest));
    let in_forest = |key: &str| rules.stands_in_cover(id(key), forest);
    // Foot and air units, research only, nothing at all.
    for key in [
        "bld.barracks",
        "bld.library",
        "bld.temple",
        "bld.airfield",
        "bld.tower",
        "bld.lumber_mill",
    ] {
        assert!(in_forest(key), "{key} stands in the forest");
    }
    // Task 237: walls, gates and the minefield stand in the forest.
    for key in [
        "bld.palisade",
        "bld.palisade_gate",
        "bld.stone_wall",
        "bld.wall_gate",
        "bld.minefield",
    ] {
        assert!(in_forest(key), "{key} stands in the forest");
    }
    // Vehicles (the stable's cavalry lines end as vehicles and the stable becomes the vehicle
    // plant), ships, starships, cities, walls and resource buildings.
    for key in [
        "bld.stable",
        "bld.vehicle_plant",
        "bld.factory",
        "bld.siege_workshop",
        "bld.market",
        "bld.dock",
        "bld.spaceport",
        "bld.city",
        "bld.auto_colony",
        "bld.woodcutter_camp",
        "bld.farm",
        "bld.mine",
        "bld.university",
    ] {
        assert!(!in_forest(key), "{key} stays out of the forest");
    }
    // Only the training keeps the stable and the vehicle plant out; cities, walls and
    // resource buildings keep their own rules.
    for key in ["bld.stable", "bld.vehicle_plant", "bld.dock"] {
        assert!(rules.judged_for_cover(id(key)), "{key}");
    }
    for key in ["bld.city", "bld.woodcutter_camp", "bld.university"] {
        assert!(!rules.judged_for_cover(id(key)), "{key}");
    }
    // No other terrain is cover: mountains are entered by nobody, ice feeds no gather site.
    for key in ["ter.mountain", "ter.ice", "ter.plain", "ter.deep"] {
        assert!(!rules.is_cover(id(key)), "{key}");
    }
}
