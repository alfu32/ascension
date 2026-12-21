// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Task 232: the ascended planet. Two ascended players choose their sides and avatars, the
//! avatars stand far apart on Empyrean, the planet heals them, a material unit cannot harm
//! them, they fight, one dies and its player is defeated; the survivor descends. Run twice
//! with equal state hashes, and restored from a snapshot in the middle.

use crate::{
    ASCEND_EVIL, ASCEND_GOOD, BodyId, BodyInfo, Command, EntityId, PlanetSurface, Player, PlayerId,
    PlayerStatus, Pos, Side, SimError, SystemInfo, UniverseSetup, World,
};
use rom_geo::CubeSurface;
use rom_rules::{BodyKind, DefId, EntityClass, Rules, build_rules_db};
use std::{collections::BTreeMap, sync::Arc};

const P1: PlayerId = PlayerId(1);
const P2: PlayerId = PlayerId(2);
const P3: PlayerId = PlayerId(3);
const HOME: BodyId = BodyId(2);
const EMPYREAN: BodyId = BodyId(4);
const N: u32 = 24;

fn rules() -> Arc<Rules> {
    let db = build_rules_db(
        include_str!("../../../db/schema.sql"),
        include_str!("../../../db/seed.sql"),
    )
    .unwrap();
    Arc::new(Rules::load(&db).unwrap())
}

fn plain(rules: &Rules, n: u32) -> PlanetSurface {
    let plain = rules.id_of("ter.plain").unwrap();
    PlanetSurface {
        surface: CubeSurface { n },
        terrain: vec![plain; 6 * (n * n) as usize],
        nodes: Vec::new(),
    }
}

/// A home system with player three's planet, and the celestial home: a black hole and
/// Empyrean with its surface. Players one and two are ascended with the last age and every
/// technology of the library; player three is material.
fn world() -> World {
    let rules = rules();
    let body = |id: u32, system: u32, kind: BodyKind| BodyInfo {
        id: BodyId(id),
        system,
        kind,
        name: format!("Body {id}"),
        orbit_radius: if id % 2 == 1 { 0 } else { 6000 },
        orbit_angle_mdeg: 40_000,
        n: matches!(kind, BodyKind::Habitable | BodyKind::Celestial).then_some(N),
        home_race: None,
        node_type: None,
    };
    let system = |id: u32, x: i32| SystemInfo {
        id,
        name: format!("System {id}"),
        x,
        y: 0,
        z: 0,
        constellation: String::new(),
        cluster: None,
    };
    let setup = UniverseSetup {
        systems: vec![system(1, 0), system(2, 900)],
        bodies: vec![
            body(1, 1, BodyKind::Star),
            body(2, 1, BodyKind::Habitable),
            body(3, 2, BodyKind::BlackHole),
            body(4, 2, BodyKind::Celestial),
        ],
        routes: Vec::new(),
        planets: BTreeMap::from([(HOME, plain(&rules, N)), (EMPYREAN, plain(&rules, N))]),
        figure: Vec::new(),
        dormant: BTreeMap::new(),
    };
    let last = rules.ages.values().max_by_key(|a| a.ordinal).unwrap().id;
    let players = (1..=3)
        .map(|n| Player {
            id: PlayerId(n),
            team: n,
            faction: rules.id_of("nation.romans").unwrap(),
            age: last,
            resources: BTreeMap::new(),
            techs: rules
                .ascension_requirements()
                .into_iter()
                .map(|t| (t, 1))
                .collect(),
        })
        .collect();
    let homes = BTreeMap::from([(P1, HOME), (P2, HOME), (P3, HOME)]);
    let mut w = World::from_universe(rules, setup, 7, players, homes).unwrap();
    let city = w.rules.id_of("bld.city").unwrap();
    w.place_for_setup(city, P3, Pos::on(HOME, 0, 12_500, 12_500))
        .unwrap();
    for p in [P1, P2] {
        w.victory.statuses.insert(p, PlayerStatus::Ascended);
        w.ascension.ascended.insert(p, 0);
        w.ascension.times.insert(p, 1);
    }
    w
}

fn choose(
    w: &mut World,
    player: PlayerId,
    side: Side,
    avatar: Option<DefId>,
) -> Result<(), SimError> {
    w.submit(Command {
        player,
        executor: EntityId(0),
        kind: side.order_kind().into(),
        subject: avatar,
        target_entity: None,
        target_pos: None,
        queue: false,
        text: None,
        facing: None,
    })
    .map(|_| ())
}

fn command(player: PlayerId, executor: EntityId, kind: &str) -> Command {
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

/// The armed choices of `player`, weakest first by hit points (then id).
fn armed_choices(w: &World, player: PlayerId) -> Vec<DefId> {
    let mut choices: Vec<DefId> = w
        .avatar_choices(player)
        .into_iter()
        .filter(|t| !w.rules.entity_types[t].weapons.is_empty())
        .collect();
    choices.sort_by_key(|t| (w.rules.entity_types[t].hp, *t));
    choices
}

#[test]
fn the_choices_are_land_units_the_faction_could_train() {
    let w = world();
    let choices = w.avatar_choices(P1);
    assert!(!choices.is_empty());
    for t in &choices {
        let et = &w.rules.entity_types[t];
        assert_eq!(et.class, EntityClass::Unit);
        let m = et.movement.as_ref().expect("moves");
        assert!(!w.rules.movement_classes[&m.movement_class_id].flies);
        assert_eq!((m.climb_ticks, m.takeoff_ticks), (0, 0));
        assert!(w.rules.is_available(*t, w.players[&P1].faction));
    }
    // No aircraft, ship or spacecraft (by their movement, not their keys).
    let flyer = w
        .rules
        .entity_types
        .values()
        .find(|et| {
            et.movement.as_ref().is_some_and(|m| {
                m.takeoff_ticks > 0 || w.rules.movement_classes[&m.movement_class_id].flies
            })
        })
        .unwrap()
        .id;
    assert!(!choices.contains(&flyer));
    // Nor anything the content tags as a ship, an aircraft or a starship (checked here only).
    for role in ["ship", "aircraft", "starship", "orbital_craft"] {
        let tag = w.rules.tags.iter().find(|(_, t)| t.key == role).unwrap().0;
        assert!(
            choices.iter().all(|t| !w
                .rules
                .tags_by_def
                .get(t)
                .is_some_and(|tags| tags.contains(tag))),
            "{role}"
        );
    }
    // A material player has nothing to choose yet; an ascended one chooses once.
    let mut w = w;
    assert!(w.choosing_path(P1) && !w.choosing_path(P3));
    assert_eq!(
        choose(&mut w, P3, Side::Good, Some(choices[0])),
        Err(SimError::OrdersClosed)
    );
    assert_eq!(
        choose(&mut w, P1, Side::Good, Some(flyer)),
        Err(SimError::NotAnAvatar)
    );
    assert_eq!(
        choose(&mut w, P1, Side::Good, None),
        Err(SimError::NotAnAvatar)
    );
    choose(&mut w, P1, Side::Good, Some(choices[0])).unwrap();
    assert!(!w.choosing_path(P1));
    assert_eq!(
        choose(&mut w, P1, Side::Evil, Some(choices[0])),
        Err(SimError::PathChosen)
    );
    w.step();
    assert_eq!(w.side(P1), Some(Side::Good));
    let avatar = w.avatar(P1).unwrap();
    assert_eq!(w.entity(avatar).unwrap().pos.body, EMPYREAN);
    assert_eq!(
        choose(&mut w, P1, Side::Evil, Some(choices[0])),
        Err(SimError::PathChosen)
    );
    // It moves and fights; it builds and leaves nothing.
    let mut go = command(P1, avatar, "move");
    go.target_pos = Some(w.offset(w.entity(avatar).unwrap().pos, 3000, 0));
    w.submit(go).unwrap();
    assert_eq!(
        w.submit(command(P1, avatar, "disband")),
        Err(SimError::OrdersClosed)
    );
    // Empyrean is nobody's land: the territory victory counts only the home planet.
    let ground = 6 * u64::from(N * N);
    assert_eq!(w.victory.ownable_tiles, ground);
}

/// The scenario, restored from a snapshot `restore_at` ticks into the fight if asked; returns
/// the hashes after each stage.
fn scenario(restore_at: Option<u64>) -> Vec<u64> {
    let mut w = world();
    let mut hashes = Vec::new();
    let choices = armed_choices(&w, P1);
    let (weak, strong) = (choices[0], *choices.last().unwrap());
    choose(&mut w, P1, Side::Good, Some(strong)).unwrap();
    choose(&mut w, P2, Side::Evil, Some(weak)).unwrap();
    w.step();
    let (a1, a2) = (w.avatar(P1).unwrap(), w.avatar(P2).unwrap());
    let (p1, p2) = (w.entity(a1).unwrap().pos, w.entity(a2).unwrap().pos);
    assert!(p1.face != p2.face, "the avatars stand apart: {p1:?} {p2:?}");
    hashes.push(w.hash());

    // Healing: 2 % of its hit points every game second.
    let max = w.entity(a1).unwrap().max_hp;
    w.entities[a1.0 as usize].as_mut().unwrap().hp = max / 2;
    while !w.tick().is_multiple_of(20) {
        w.step();
    }
    let healed = w.entity(a1).unwrap().hp;
    for _ in 0..20 {
        w.step();
    }
    let pct = w.rules.constant("ascended.avatar_heal_pct").unwrap();
    assert_eq!(
        w.entity(a1).unwrap().hp,
        (healed + (max * pct / 100).max(1)).min(max)
    );
    hashes.push(w.hash());

    // A material unit cannot harm an avatar: player three's soldiers set beside the avatar of
    // player two (no route leads there; the test puts them there) and ordered to attack.
    let soldier = w.rules.id_of("unit.rifleman").unwrap();
    let near = w.offset(w.entity(a2).unwrap().pos, 1500, 0);
    let s = w.place_for_setup(soldier, P3, near).unwrap();
    let mut attack = command(P3, s, "attack");
    attack.target_entity = Some(a2);
    w.submit(attack).unwrap();
    let before = w.entity(a2).unwrap().hp;
    let mut lowest = before;
    for _ in 0..200 {
        w.step();
        if let Some(e) = w.entity(a2) {
            lowest = lowest.min(e.hp);
        }
    }
    assert_eq!(lowest, before, "the soldier never hurt the avatar");
    hashes.push(w.hash());

    // Arrival grace (task 252): nothing harms an avatar at first, and an avatar that attacks
    // another loses its own grace at once. Player one's goes for player two's; the blows stay
    // short of it (and the walk takes less than the grace) until player two's grace is over.
    let grace_end = w.ascended_path(P2).unwrap().grace_end;
    assert!(w.grace_ticks_left(a1) > 0 && w.grace_ticks_left(a2) > 0);
    let mut attack = command(P1, a1, "attack");
    attack.target_entity = Some(a2);
    w.submit(attack).unwrap();
    let full = w.entity(a2).unwrap().max_hp;
    while w.tick() < grace_end {
        w.step();
        assert_eq!(
            w.entity(a2).unwrap().hp,
            full,
            "player two's avatar is safe"
        );
        assert_eq!(w.grace_ticks_left(a2), grace_end - w.tick());
    }
    assert_eq!(w.grace_ticks_left(a1), 0, "its attack ended its grace");
    assert_eq!(w.grace_ticks_left(a2), 0);
    let mut restored = false;
    let start = w.tick();
    let limit = start + 20_000;
    while w.player_status(P2) == Some(PlayerStatus::Ascended) {
        assert!(w.tick() < limit, "the fight ends");
        if restore_at.is_some_and(|t| w.tick() >= start + t) && !restored {
            w = World::restore(w.rules.clone(), w.snapshot()).unwrap();
            restored = true;
        }
        w.step();
    }
    assert_eq!(
        restored,
        restore_at.is_some(),
        "restored in the middle of the fight"
    );
    let fell = w.tick() - 1;
    assert_eq!(w.player_status(P2), Some(PlayerStatus::Defeated));
    assert_eq!(w.tally(P2).unwrap().defeated, Some((fell, Some(P1))));
    assert!(w.entity(a2).is_none() && w.avatar(P2).is_none());
    assert_eq!(w.ascended_path(P1).map(|p| p.side), Some(Side::Good));
    hashes.push(w.hash());

    // Descending removes the avatar and ends the side; a later ascension chooses again.
    let mut down = command(P1, EntityId(0), "descend");
    let site = w
        .find_city_site(P1, HOME, Pos::on(HOME, 2, 12_500, 12_500))
        .unwrap();
    down.target_pos = Some(site);
    w.submit(down).unwrap();
    w.step();
    assert_eq!(w.player_status(P1), Some(PlayerStatus::Playing));
    assert!(w.entity(a1).is_none() && w.ascended_path(P1).is_none());
    hashes.push(w.hash());
    hashes
}

#[test]
fn two_avatars_fight_one_falls_and_its_player_is_defeated_deterministically() {
    let a = scenario(None);
    let b = scenario(None);
    assert_eq!(a, b);
    // Restored from a snapshot in the middle of the fight, it ends alike.
    let c = scenario(Some(40));
    assert_eq!(a, c);
}

#[test]
fn an_avatar_is_safe_for_its_grace_and_has_three_times_the_hit_points() {
    let mut w = world();
    let choices = armed_choices(&w, P1);
    let kind = choices[0];
    choose(&mut w, P1, Side::Good, Some(kind)).unwrap();
    choose(&mut w, P2, Side::Evil, Some(kind)).unwrap();
    w.step();
    let a1 = w.avatar(P1).unwrap();
    // Hit points: the type's, three times, full.
    let base = w.rules.entity_types[&kind].hp;
    let pct = w.rules.constant("ascended.avatar_hp_pct").unwrap();
    assert_eq!(pct, 300);
    let e = w.entity(a1).unwrap();
    assert_eq!((e.max_hp, e.hp), (base * 3, base * 3));
    // The heal scales with the new maximum: 2 % of it each game second.
    w.entities[a1.0 as usize].as_mut().unwrap().hp = base;
    while !w.tick().is_multiple_of(20) {
        w.step();
    }
    let before = w.entity(a1).unwrap().hp;
    for _ in 0..20 {
        w.step();
    }
    let rate = w.rules.constant("ascended.avatar_heal_pct").unwrap();
    assert_eq!(w.entity(a1).unwrap().hp, before + base * 3 * rate / 100);
    // The grace: the appearing tick plus the constant; nothing wounds it, then everything does.
    let grace = w.rules.constant("ascended.avatar_grace_ticks").unwrap() as u64;
    assert_eq!(grace, 6000);
    let end = w.ascended_path(P1).unwrap().grace_end;
    assert!(
        (grace..=grace + 1).contains(&end),
        "from the tick it appeared"
    );
    while w.tick() < end - 1 {
        w.step();
    }
    assert_eq!(w.grace_ticks_left(a1), end - w.tick());
    assert!(w.grace_ticks_left(a1) > 0 && !w.may_wound(P2, a1));
    w.step();
    assert_eq!(w.grace_ticks_left(a1), 0);
    assert!(w.may_wound(P2, a1), "one tick after the grace");
    // Material players never harm an avatar, grace or none.
    assert!(!w.may_wound(P3, a1));
    // A save and a restore keep the grace on the same tick.
    let mut fresh = world();
    choose(&mut fresh, P1, Side::Good, Some(kind)).unwrap();
    fresh.step();
    let want = fresh.ascended_path(P1).unwrap().grace_end;
    let back = World::restore(fresh.rules.clone(), fresh.snapshot()).unwrap();
    assert_eq!(back.ascended_path(P1).unwrap().grace_end, want);
    assert_eq!(back.hash(), fresh.hash());
}

#[test]
fn the_kinds_name_their_sides() {
    assert_eq!(Side::of_order(ASCEND_GOOD), Some(Side::Good));
    assert_eq!(Side::of_order(ASCEND_EVIL), Some(Side::Evil));
    assert_eq!(Side::parse(Side::Evil.key()), Some(Side::Evil));
    assert_eq!(Side::of_order("descend"), None);
}
