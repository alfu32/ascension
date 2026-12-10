// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Task 236: computer players play the ascended game on a small universe of six systems and the
//! celestial home. A computer player that ascends with rivals left takes the evil and destroys
//! their cities, then planets, then star systems until it wins, never an ally's; its avatar
//! fights an enemy avatar sent at it. One that ascends with nothing left to gain takes the good,
//! brings the bodies to life, creates bodies and stars until it wins, and places stellarators on
//! its ally's planet. A material computer player sends its army through a stellarator when the
//! way on the ground is long. Every scenario runs twice with equal hashes.
//!
//! The cooldowns are shortened here; `win_timings_with_the_seed_constants` (ignored, run it with
//! `--ignored --nocapture`) measures both sides with the seed's.

use rom_ai::Brain;
use rom_geo::CubeSurface;
use rom_rules::{BodyKind, DefId, Rules, build_rules_db};
use rom_sim::{
    BodyId, BodyInfo, Command, DormantSurface, EndReason, EntityId, GO_THROUGH, PLACE_STELLARATOR,
    PlanetSurface, Player, PlayerId, PlayerStatus, Pos, RouteInfo, Side, SystemInfo, UniverseSetup,
    World,
};
use std::{collections::BTreeMap, sync::Arc};

const P1: PlayerId = PlayerId(1);
const P2: PlayerId = PlayerId(2);
const P3: PlayerId = PlayerId(3);
const P4: PlayerId = PlayerId(4);
const P5: PlayerId = PlayerId(5);
/// The home planet (system 1), the second planet (system 2), the ally's planet (system 6) and
/// Empyrean.
const HOME: BodyId = BodyId(2);
const SECOND: BodyId = BodyId(6);
const ALLY: BodyId = BodyId(15);
const EMPYREAN: BodyId = BodyId(17);
/// The resource bodies, each with a dormant surface.
const ROCKS: [BodyId; 6] = [
    BodyId(3),
    BodyId(4),
    BodyId(7),
    BodyId(9),
    BodyId(11),
    BodyId(13),
];
/// The ally's system.
const ALLY_SYSTEM: u32 = 6;

/// The rules with quick ages (so the ascension is quick) and, when `quick`, short cooldowns.
fn rules(quick: bool) -> Arc<Rules> {
    let db = build_rules_db(
        include_str!("../../../db/schema.sql"),
        include_str!("../../../db/seed.sql"),
    )
    .unwrap();
    db.execute_batch("UPDATE tech SET research_ticks=20 WHERE kind='age';")
        .unwrap();
    let mut rules = Rules::load(&db).unwrap();
    if quick {
        for (key, value) in [
            ("ascended.destroy_city_cooldown", 300),
            ("ascended.destroy_planet_cooldown", 600),
            ("ascended.destroy_star_cooldown", 900),
            ("ascended.create_body_cooldown", 200),
            ("ascended.create_star_cooldown", 400),
            ("ascended.stellarator_cooldown", 200),
        ] {
            rules.game_constants.get_mut(key).unwrap().value = value;
        }
    }
    Arc::new(rules)
}

fn plain(rules: &Rules, n: u32) -> PlanetSurface {
    let plain = rules.id_of("ter.plain").unwrap();
    PlanetSurface {
        surface: CubeSurface { n },
        terrain: vec![plain; 6 * (n * n) as usize],
        nodes: Vec::new(),
    }
}

/// Six systems in two rows of three and the celestial home: the home planet with two ore
/// bodies (system 1), a second planet with one (system 2), one ore body in each of systems 3 to
/// 5, the ally's planet in system 6, and the black hole with Empyrean.
fn universe(rules: &Rules) -> UniverseSetup {
    let ore = rules.id_of("node.ore_asteroid").unwrap();
    let barren = rules.id_of("ter.barren").unwrap();
    let body = |id: u32, system: u32, kind: BodyKind, orbit: i32| BodyInfo {
        id: BodyId(id),
        system,
        kind,
        name: format!("Body {id}"),
        orbit_radius: orbit,
        orbit_angle_mdeg: (id as i32 * 70_000) % 360_000,
        n: match kind {
            BodyKind::Habitable if id == ALLY.0 => Some(48),
            BodyKind::Habitable => Some(32),
            BodyKind::Celestial => Some(24),
            _ => None,
        },
        home_race: None,
        node_type: (kind == BodyKind::Resource).then_some(ore),
    };
    let system = |id: u32, x: i32, y: i32| SystemInfo {
        id,
        name: format!("System {id}"),
        x,
        y,
        z: 0,
        constellation: String::new(),
        cluster: Some(1),
    };
    let route = |a: u32, b: u32| RouteInfo {
        system_a: a,
        system_b: b,
        length: 300,
    };
    UniverseSetup {
        systems: vec![
            system(1, 0, 0),
            system(2, 300, 0),
            system(3, 600, 0),
            system(4, 0, 300),
            system(5, 300, 300),
            system(6, 600, 300),
            SystemInfo {
                cluster: None,
                ..system(7, 3000, 3000)
            },
        ],
        bodies: vec![
            body(1, 1, BodyKind::Star, 0),
            body(2, 1, BodyKind::Habitable, 6000),
            body(3, 1, BodyKind::Resource, 2000),
            body(4, 1, BodyKind::Resource, 10_000),
            body(5, 2, BodyKind::Star, 0),
            body(6, 2, BodyKind::Habitable, 6000),
            body(7, 2, BodyKind::Resource, 2000),
            body(8, 3, BodyKind::Star, 0),
            body(9, 3, BodyKind::Resource, 4000),
            body(10, 4, BodyKind::Star, 0),
            body(11, 4, BodyKind::Resource, 4000),
            body(12, 5, BodyKind::Star, 0),
            body(13, 5, BodyKind::Resource, 4000),
            body(14, 6, BodyKind::Star, 0),
            body(15, 6, BodyKind::Habitable, 6000),
            body(16, 7, BodyKind::BlackHole, 0),
            body(17, 7, BodyKind::Celestial, 6000),
        ],
        routes: vec![
            route(1, 2),
            route(2, 3),
            route(1, 4),
            route(2, 5),
            route(3, 6),
            route(4, 5),
            route(5, 6),
        ],
        planets: BTreeMap::from([
            (HOME, plain(rules, 32)),
            (SECOND, plain(rules, 32)),
            (ALLY, plain(rules, 48)),
            (EMPYREAN, plain(rules, 24)),
        ]),
        figure: Vec::new(),
        dormant: ROCKS
            .iter()
            .map(|b| {
                (
                    *b,
                    DormantSurface {
                        n: 8,
                        terrain: barren,
                    },
                )
            })
            .collect(),
    }
}

/// The middle of a face of a planet of `n` tiles.
fn middle(body: BodyId, face: u8, n: i32) -> Pos {
    Pos::on(body, face, n * 500, n * 500)
}

/// A world of players `1..=count` (Romans of the last age, every technology of the library,
/// rich, with the Stellarator Survey), on the teams given; `cities` places each player's cities (body, face).
fn world(
    rules: &Arc<Rules>,
    teams: &[u32],
    cities: &[(PlayerId, BodyId, u8)],
    libraries: &[(PlayerId, BodyId, u8)],
) -> World {
    let roman = rules.id_of("nation.romans").unwrap();
    let last = rules.ages.values().max_by_key(|a| a.ordinal).unwrap().id;
    let first = rules.ages.values().min_by_key(|a| a.ordinal).unwrap().id;
    let players = std::iter::once(0)
        .chain(teams.iter().copied())
        .enumerate()
        .map(|(n, team)| Player {
            id: PlayerId(n as u32),
            team,
            faction: roman,
            age: if n == 0 { first } else { last },
            resources: if n == 0 {
                BTreeMap::new()
            } else {
                rules.resources.keys().map(|r| (*r, 100_000)).collect()
            },
            techs: if n == 0 {
                BTreeMap::new()
            } else {
                rules
                    .ascension_requirements()
                    .into_iter()
                    .chain(rules.id_of("tech.stellarator_survey"))
                    .map(|t| (t, 1))
                    .collect()
            },
        })
        .collect();
    let homes = (1..=teams.len() as u32)
        .map(|p| (PlayerId(p), HOME))
        .collect();
    let mut w =
        World::from_universe(Arc::clone(rules), universe(rules), 5, players, homes).unwrap();
    let id = |key| rules.id_of(key).unwrap();
    let n = |body: BodyId| if body == ALLY { 48 } else { 32 };
    for (player, body, face) in cities {
        w.place_for_setup(id("bld.city"), *player, middle(*body, *face, n(*body)))
            .unwrap();
    }
    for (player, body, face) in libraries {
        let at = middle(*body, *face, n(*body));
        w.place_for_setup(id("bld.library"), *player, w.offset(at, 9000, 0))
            .unwrap();
    }
    w
}

/// Orders the ascension at `player`'s library, as the button does.
fn ascend(w: &mut World, player: PlayerId) {
    let rules = Arc::clone(w.rules());
    let (library, tech) = w
        .entities()
        .filter(|e| e.owner == player)
        .find_map(|e| {
            let row = rules
                .production
                .get(&e.type_id)?
                .iter()
                .find(|p| rules.ascends(p.product_def_id))?;
            Some((e.id, row.product_def_id))
        })
        .expect("a library");
    w.submit(Command {
        player,
        executor: library,
        kind: "research".into(),
        subject: Some(tech),
        target_entity: None,
        target_pos: None,
        queue: false,
        text: None,
        facing: None,
    })
    .unwrap();
}

fn order(player: PlayerId, executor: EntityId, kind: &str) -> Command {
    Command {
        player,
        executor,
        kind: kind.into(),
        subject: None,
        target_entity: None,
        target_pos: None,
        queue: false,
        text: None,
        facing: None,
    }
}

/// Steps the world with the brains until `until` holds or `ticks` pass; returns the tick.
fn run(
    w: &mut World,
    brains: &mut [Brain],
    ticks: u64,
    mut each: impl FnMut(&mut World),
    until: impl Fn(&World) -> bool,
) -> u64 {
    for _ in 0..ticks {
        for brain in brains.iter_mut() {
            brain.step(w);
        }
        each(w);
        w.step();
        if until(w) {
            break;
        }
    }
    w.tick()
}

fn won(w: &World) -> Option<PlayerId> {
    match w.match_end()?.reason {
        EndReason::AscendedVictory { player } => Some(player),
        _ => None,
    }
}

/// The evil's world: player one (a computer, team 1) and its ally four (team 1, on its own
/// planet); rivals two and three with seven cities on the home and the second planet; player
/// five (a person, team 5) who ascends too.
fn evil_world(rules: &Arc<Rules>) -> World {
    world(
        rules,
        &[1, 2, 3, 1, 5],
        &[
            (P1, HOME, 0),
            (P2, HOME, 1),
            (P2, HOME, 2),
            (P2, HOME, 3),
            (P3, HOME, 4),
            (P3, HOME, 5),
            (P3, SECOND, 0),
            (P2, SECOND, 1),
            (P4, ALLY, 0),
            (P5, SECOND, 3),
        ],
        &[(P1, HOME, 0), (P5, SECOND, 3)],
    )
}

/// The weakest armed avatar `player` may take, by hit points.
fn weakest_avatar(w: &World, player: PlayerId) -> DefId {
    let rules = w.rules();
    w.avatar_choices(player)
        .into_iter()
        .filter(|id| !rules.entity_types[id].weapons.is_empty())
        .min_by_key(|id| (rules.entity_types[id].hp, *id))
        .unwrap()
}

/// The armed land unit of `player` with the most hit points (the lower id on a tie).
fn strongest_land_unit(w: &World, player: PlayerId) -> DefId {
    let rules = w.rules();
    w.avatar_choices(player)
        .into_iter()
        .filter(|id| !rules.entity_types[id].weapons.is_empty())
        .max_by_key(|id| (rules.entity_types[id].hp, std::cmp::Reverse(*id)))
        .unwrap()
}

/// What the evil scenario gives: the winning tick, the tick each power was first used, and the
/// final hash.
#[derive(Debug, PartialEq, Eq)]
struct EvilRun {
    won: u64,
    cities: u64,
    planets: u64,
    systems: u64,
    hash: u64,
}

fn evil_run(rules: &Arc<Rules>, ticks: u64, rival_avatar: bool) -> EvilRun {
    let mut w = evil_world(rules);
    let mut brains = vec![Brain::new(Arc::clone(rules), P1, "balanced", "moderate", 9).unwrap()];
    ascend(&mut w, P1);
    if rival_avatar {
        ascend(&mut w, P5);
    }
    let mut first = [0u64; 3];
    let mut sent = false;
    let end = run(
        &mut w,
        &mut brains,
        ticks,
        |w| {
            // Player five chooses the evil with its weakest avatar, then sends it at player
            // one's.
            if rival_avatar && w.choosing_path(P5) {
                let avatar = weakest_avatar(w, P5);
                w.submit(Command {
                    subject: Some(avatar),
                    ..order(P5, EntityId(0), Side::Evil.order_kind())
                })
                .unwrap();
            }
            if rival_avatar
                && !sent
                && let (Some(mine), Some(theirs)) = (w.avatar(P5), w.avatar(P1))
                && let Some(at) = w.entity(theirs).map(|e| e.pos)
            {
                w.submit(Command {
                    target_pos: Some(at),
                    ..order(P5, mine, "move")
                })
                .unwrap();
                sent = true;
            }
            let p = w.evil_progress(P1);
            for (slot, done) in [
                p.is_some_and(|p| p.cities > 0),
                p.is_some_and(|p| p.planets > 0),
                p.is_some_and(|p| p.systems > 0),
            ]
            .into_iter()
            .enumerate()
            {
                if done && first[slot] == 0 {
                    first[slot] = w.tick();
                }
            }
        },
        |w| won(w).is_some(),
    );
    assert_eq!(won(&w), Some(P1), "the evil won by tick {end}");
    assert_eq!(w.side(P1), Some(Side::Evil));
    // Never an ally: player four's city, planet and system stand.
    assert_eq!(w.cities(P4).len(), 1);
    assert!(!w.is_destroyed(ALLY));
    assert!(w.systems().iter().any(|s| s.id == ALLY_SYSTEM));
    // Empyrean and the celestial home stand.
    assert!(w.empyrean().is_some());
    let progress = w.evil_progress(P1).unwrap();
    assert!(progress.cities >= 5 && progress.planets >= 5 && progress.systems >= 5);
    if rival_avatar {
        // The avatar sent at player one's fell to it.
        assert_eq!(w.player_status(P5), Some(PlayerStatus::Defeated));
        assert_eq!(w.player_status(P1), Some(PlayerStatus::Ascended));
    }
    EvilRun {
        won: end,
        cities: first[0],
        planets: first[1],
        systems: first[2],
        hash: w.hash(),
    }
}

#[test]
fn a_computer_facing_rivals_takes_the_evil_and_destroys_to_its_win() {
    let rules = rules(true);
    let first = evil_run(&rules, 20_000, true);
    assert!(first.cities < first.planets && first.planets < first.systems);
    assert_eq!(first, evil_run(&rules, 20_000, true));
}

/// The good's world: player one (a computer, team 1) and its ally two (team 1) on the ally's
/// planet with three towns; nobody else.
fn good_world(rules: &Arc<Rules>) -> World {
    world(
        rules,
        &[1, 1],
        &[(P1, HOME, 0), (P2, ALLY, 0), (P2, ALLY, 2), (P2, ALLY, 4)],
        &[(P1, HOME, 0)],
    )
}

#[derive(Debug, PartialEq, Eq)]
struct GoodRun {
    won: u64,
    terraformed: u64,
    bodies: u64,
    stars: u64,
    rings: Vec<BodyId>,
    hash: u64,
}

fn good_run(rules: &Arc<Rules>, ticks: u64) -> GoodRun {
    let mut w = good_world(rules);
    let mut brains = vec![Brain::new(Arc::clone(rules), P1, "balanced", "moderate", 9).unwrap()];
    ascend(&mut w, P1);
    let mut first = [0u64; 3];
    let end = run(
        &mut w,
        &mut brains,
        ticks,
        |w| {
            let g = w.good_progress(P1);
            for (slot, done) in [
                g.is_some_and(|g| g.terraformed > 0),
                w.created_bodies().next().is_some(),
                w.created_stars().next().is_some(),
            ]
            .into_iter()
            .enumerate()
            {
                if done && first[slot] == 0 {
                    first[slot] = w.tick();
                }
            }
        },
        |w| won(w).is_some(),
    );
    assert_eq!(won(&w), Some(P1), "the good won by tick {end}");
    assert_eq!(w.side(P1), Some(Side::Good));
    assert_eq!(w.created_stars().count(), 5);
    // Every created body was brought to life.
    assert!(w.created_bodies().all(|(b, _)| w.living(b).is_some()));
    let rings: Vec<BodyId> = w
        .stellarators()
        .filter_map(|(id, _)| w.entity(id).map(|e| e.pos.body))
        .collect();
    // Where players live, two on a planet: only the ally's planet has cities.
    assert_eq!(rings, [ALLY, ALLY]);
    GoodRun {
        won: end,
        terraformed: first[0],
        bodies: first[1],
        stars: first[2],
        rings,
        hash: w.hash(),
    }
}

#[test]
fn a_computer_with_nothing_left_to_gain_takes_the_good_and_creates_to_its_win() {
    let rules = rules(true);
    let first = good_run(&rules, 20_000);
    assert!(first.terraformed < first.bodies && first.bodies < first.stars);
    assert_eq!(first, good_run(&rules, 20_000));
}

/// How fast each side wins on this universe with the seed's cooldowns, from the order to
/// ascend.
#[test]
#[ignore = "long: run with --ignored --nocapture to measure"]
fn win_timings_with_the_seed_constants() {
    let rules = rules(false);
    let good = good_run(&rules, 400_000);
    println!(
        "good: won at {} (first body brought to life {}, first body created {}, first star {}), \
         stellarators on {:?}, hash {:016x}",
        good.won, good.terraformed, good.bodies, good.stars, good.rings, good.hash
    );
    let evil = evil_run(&rules, 800_000, false);
    println!(
        "evil: won at {} (first city {}, first planet {}, first system {}), hash {:016x}",
        evil.won, evil.cities, evil.planets, evil.systems, evil.hash
    );
}

/// A free place for a stellarator about `at`, searched outwards.
fn ring_place(w: &World, player: PlayerId, at: Pos) -> Pos {
    (6..30)
        .flat_map(|r| [(r, 0), (0, r), (-r, 0), (0, -r)])
        .map(|(dx, dy)| w.offset(at, dx * 1000, dy * 1000))
        .find_map(|p| w.stellarator_site(player, p, 0).ok())
        .expect("room for a stellarator")
}

/// The ground scenario: on the ally's (large) planet player two, a computer with the
/// Stellarator Survey and an army, and player three's guarded town across the planet (one of
/// player two's soldiers has seen it); player one, a
/// person of the good, placed a stellarator beside each. Returns the tick the first of player
/// two's units went through, and the hash.
fn ground_run(rules: &Arc<Rules>) -> (u64, u64) {
    let mut w = world(
        rules,
        &[1, 2, 3],
        &[(P1, HOME, 0), (P2, ALLY, 0), (P3, ALLY, 2)],
        &[(P1, HOME, 0)],
    );
    let mut ours = vec![Brain::new(Arc::clone(rules), P2, "balanced", "tough", 4).unwrap()];
    ascend(&mut w, P1);
    for _ in 0..2000 {
        if w.choosing_path(P1) {
            break;
        }
        w.step();
    }
    assert!(w.choosing_path(P1), "player one ascended");
    let avatar = weakest_avatar(&w, P1);
    w.submit(Command {
        subject: Some(avatar),
        ..order(P1, EntityId(0), Side::Good.order_kind())
    })
    .unwrap();
    w.step();
    let home = middle(ALLY, 0, 48);
    let far = middle(ALLY, 2, 48);
    for at in [home, far] {
        let place = ring_place(&w, P1, at);
        w.submit(Command {
            target_pos: Some(place),
            ..order(P1, EntityId(0), PLACE_STELLARATOR)
        })
        .unwrap();
        // The good's wait between two stellarators.
        for _ in 0..rules.constant("ascended.stellarator_cooldown").unwrap() {
            w.step();
        }
    }
    assert_eq!(w.stellarators().count(), 2);
    // Player two's army, and one soldier that has seen player three's towns.
    let soldier = strongest_land_unit(&w, P2);
    for k in 0..24 {
        let at = w.offset(home, -6000 + (k % 6) * 2000, -9000 - (k / 6) * 2000);
        w.spawn(soldier, P2, at).unwrap();
    }
    w.spawn(soldier, P2, w.offset(far, 0, -12_000)).unwrap();
    for k in 0..2 {
        w.spawn(soldier, P3, w.offset(far, -3000 + k * 2000, -6000))
            .unwrap();
    }
    let mut through = None;
    run(
        &mut w,
        &mut ours,
        20_000,
        |w| {
            if through.is_none()
                && w.entities().any(|e| {
                    e.owner == P2 && e.orders().front().is_some_and(|o| o.kind == GO_THROUGH)
                })
            {
                through = Some(w.tick());
            }
        },
        |w| {
            // Done once a unit of player two came out beside player three's stellarator.
            w.stellarator_links().any(|(_, l)| {
                l.player == P2
                    && l.to.is_some_and(|to| {
                        let ring = w.entity(to).unwrap().pos;
                        w.entities().any(|e| {
                            e.owner == P2
                                && e.pos.body == ring.body
                                && w.distance(e.pos, ring).is_some_and(|d| d <= 8000)
                        })
                    })
            })
        },
    );
    let through = through.expect("player two sent units through a stellarator");
    assert!(
        w.stellarator_links()
            .any(|(_, l)| l.player == P2 && l.to.is_some()),
        "player two's link opened"
    );
    (through, w.hash())
}

#[test]
fn a_material_computer_takes_the_stellarator_when_the_ground_is_long() {
    let rules = rules(true);
    let first = ground_run(&rules);
    assert_eq!(first, ground_run(&rules));
}
