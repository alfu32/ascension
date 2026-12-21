// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Task 235: the stellarator. An ascended player of the good places two stellarators on the
//! home planet and one on a planet of the next system; a material player dials the far system's
//! address, sends a unit through and sees it come out beside the far one at once; the refused
//! cases; the link closing by itself after its time and by its player; a dial with no answer; the
//! address book and the survey. Run twice with equal state hashes, and restored from a snapshot in
//! the middle of a dial and of a link.

use crate::{
    BodyId, BodyInfo, CLOSE_STELLARATOR, Command, DIAL_STELLARATOR, EntityId, GO_THROUGH,
    OrderStatus, PLACE_STELLARATOR, PlanetSurface, Player, PlayerId, PlayerStatus, Pos, RouteInfo,
    Side, SimError, StellaratorAddress, SystemInfo, UniverseSetup, World,
};
use rom_geo::CubeSurface;
use rom_rules::{BodyKind, Rules, build_rules_db};
use std::{collections::BTreeMap, sync::Arc};

const P1: PlayerId = PlayerId(1);
const P2: PlayerId = PlayerId(2);
const P3: PlayerId = PlayerId(3);
const HOME: BodyId = BodyId(2);
const FAR: BodyId = BodyId(5);
const N: u32 = 24;
/// Shortened for the test (the seed's numbers are checked apart).
const COOLDOWN: u64 = 40;
const DIAL: u64 = 20;
/// The home system's address (at the extent's low corner) and the far one's (x at its top).
const HOME_ADDRESS: &str = "000";
const FAR_ADDRESS: &str = "Z00";

fn rules() -> Arc<Rules> {
    rules_with(COOLDOWN)
}

fn rules_with(cooldown: u64) -> Arc<Rules> {
    let db = build_rules_db(
        include_str!("../../../db/schema.sql"),
        include_str!("../../../db/seed.sql"),
    )
    .unwrap();
    let mut rules = Rules::load(&db).unwrap();
    for (key, value) in [
        ("ascended.stellarator_cooldown", cooldown as i64),
        ("stellarator.dial_ticks", DIAL as i64),
        ("stellarator.link_days", 1),
    ] {
        rules.game_constants.get_mut(key).unwrap().value = value;
    }
    Arc::new(rules)
}

/// Two systems joined by a route, each with a habitable planet of plain land. Player one is
/// ascended (it will choose the good); players two and three are material, each with a unit on
/// the home planet.
fn world() -> World {
    world_with(rules())
}

fn world_with(rules: Arc<Rules>) -> World {
    let plain = rules.id_of("ter.plain").unwrap();
    let body = |id: u32, system: u32, kind: BodyKind| BodyInfo {
        id: BodyId(id),
        system,
        kind,
        name: format!("Body {id}"),
        orbit_radius: if kind == BodyKind::Star { 0 } else { 6000 },
        orbit_angle_mdeg: 0,
        n: (kind == BodyKind::Habitable).then_some(N),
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
        cluster: Some(1),
    };
    let planet = || PlanetSurface {
        surface: CubeSurface { n: N },
        terrain: vec![plain; 6 * (N * N) as usize],
        nodes: Vec::new(),
    };
    let setup = UniverseSetup {
        systems: vec![system(1, 0), system(2, 300)],
        bodies: vec![
            body(1, 1, BodyKind::Star),
            body(2, 1, BodyKind::Habitable),
            body(4, 2, BodyKind::Star),
            body(5, 2, BodyKind::Habitable),
        ],
        routes: vec![RouteInfo {
            system_a: 1,
            system_b: 2,
            length: 300,
        }],
        planets: BTreeMap::from([(HOME, planet()), (FAR, planet())]),
        figure: Vec::new(),
        dormant: BTreeMap::new(),
    };
    let players = (1..=3)
        .map(|n| Player {
            id: PlayerId(n),
            team: n,
            faction: rules.id_of("nation.romans").unwrap(),
            age: rules.id_of("age.ancient").unwrap(),
            resources: BTreeMap::new(),
            techs: BTreeMap::new(),
        })
        .collect();
    let homes = BTreeMap::from([(P1, HOME), (P2, HOME), (P3, FAR)]);
    let mut w = World::from_universe(rules, setup, 7, players, homes).unwrap();
    w.victory.statuses.insert(P1, PlayerStatus::Ascended);
    w.ascension.ascended.insert(P1, 0);
    w.ascension.times.insert(P1, 1);
    // Each material player keeps a city, far from the stellarators.
    let city = w.rules.id_of("bld.city").unwrap();
    w.place_for_setup(city, P2, Pos::on(HOME, 3, 12_500, 12_500))
        .unwrap();
    w.place_for_setup(city, P3, Pos::on(FAR, 3, 12_500, 12_500))
        .unwrap();
    let spearman = w.rules.id_of("unit.spearman").unwrap();
    let craft = w.rules.id_of("unit.orbital_fighter").unwrap();
    w.spawn(spearman, P2, Pos::on(HOME, 0, 3_500, 12_500))
        .unwrap();
    w.spawn(spearman, P2, Pos::on(HOME, 0, 3_500, 13_500))
        .unwrap();
    w.spawn(craft, P2, Pos::on(HOME, 0, 3_500, 6_500)).unwrap();
    w.spawn(spearman, P3, Pos::on(HOME, 0, 3_500, 18_500))
        .unwrap();
    w
}

fn command(player: PlayerId, kind: &str) -> Command {
    Command {
        player,
        executor: EntityId(0),
        kind: kind.into(),
        subject: None,
        target_entity: None,
        target_pos: None,
        queue: false,
        text: None,
        facing: None,
    }
}

fn place(w: &mut World, player: PlayerId, at: Pos) -> Result<EntityId, SimError> {
    w.submit(Command {
        target_pos: Some(at),
        ..command(player, PLACE_STELLARATOR)
    })?;
    Ok(w.stellarators().last().unwrap().0)
}

fn dial(w: &mut World, player: PlayerId, from: EntityId, address: &str) -> Result<(), SimError> {
    w.submit(Command {
        executor: from,
        text: Some(address.into()),
        ..command(player, DIAL_STELLARATOR)
    })
    .map(|_| ())
}

fn address(text: &str) -> StellaratorAddress {
    StellaratorAddress::parse(text).unwrap()
}

fn close(w: &mut World, player: PlayerId, from: EntityId) -> Result<(), SimError> {
    w.submit(Command {
        executor: from,
        ..command(player, CLOSE_STELLARATOR)
    })
    .map(|_| ())
}

fn go_through(w: &mut World, unit: EntityId, ring: EntityId) -> Result<(), SimError> {
    let player = w.entity(unit).unwrap().owner;
    w.submit(Command {
        executor: unit,
        target_entity: Some(ring),
        ..command(player, GO_THROUGH)
    })
    .map(|_| ())
}

fn wait(w: &mut World, ticks: u64) {
    for _ in 0..ticks {
        w.step();
    }
}

fn units(w: &World, player: PlayerId) -> Vec<EntityId> {
    let spearman = w.rules.id_of("unit.spearman").unwrap();
    w.entities()
        .filter(|e| e.owner == player && e.type_id == spearman)
        .map(|e| e.id)
        .collect()
}

/// The stellarators placed: two on the home planet, one on the far one; and the refused
/// placements.
fn placed(w: &mut World) -> [EntityId; 3] {
    let a_at = Pos::on(HOME, 0, 12_000, 12_000);
    // Only the good places one.
    assert_eq!(place(w, P1, a_at), Err(SimError::NotGood));
    assert_eq!(place(w, P2, a_at), Err(SimError::OrdersClosed));
    w.submit(command(P1, Side::Good.order_kind())).unwrap();
    w.step();
    let a = place(w, P1, a_at).unwrap();
    let ring = w.entity(a).unwrap();
    assert_eq!(ring.owner, PlayerId(0));
    assert!(w.is_stellarator_type(ring.type_id));
    // Its wait; then not over another building, nor off a planet.
    let b_at = Pos::on(FAR, 0, 12_000, 12_000);
    assert_eq!(place(w, P1, b_at), Err(SimError::PowerCooling));
    let ready = w.good_progress(P1).unwrap().stellarator_ready;
    assert_eq!(ready, w.tick() + COOLDOWN);
    wait(w, COOLDOWN);
    assert_eq!(
        place(w, P1, Pos::on(HOME, 0, 14_000, 12_000)),
        Err(SimError::PlacementOverlap)
    );
    let star = w.space_of(1).unwrap();
    let plane = w.body_position(star).unwrap();
    assert_eq!(place(w, P1, plane), Err(SimError::NoStellaratorSite));
    let b = place(w, P1, b_at).unwrap();
    wait(w, COOLDOWN);
    let c = place(w, P1, Pos::on(HOME, 0, 20_000, 20_000)).unwrap();
    assert_eq!(w.stellarators().count(), 3);
    [a, b, c]
}

/// Dialing the far system from the home planet, the refused uses, and a unit sent through.
fn travel(w: &mut World, [a, b, c]: [EntityId; 3]) {
    let [first, second] = units(w, P2)[..] else {
        panic!("two spearmen");
    };
    let craft = w
        .entities()
        .find(|e| w.is_craft_type(e.type_id))
        .map(|e| e.id)
        .unwrap();
    // Sent towards an idle stellarator, a unit goes there and gives up: it has no link.
    go_through(w, second, c).unwrap();
    // Any player dials an address of three symbols from a stellarator.
    assert_eq!(dial(w, P2, a, "Z0"), Err(SimError::NoAddress));
    assert_eq!(dial(w, P2, a, "Z0!"), Err(SimError::NoAddress));
    assert_eq!(
        dial(w, P2, first, FAR_ADDRESS),
        Err(SimError::NotAStellarator)
    );
    dial(w, P2, a, &FAR_ADDRESS.to_lowercase()).unwrap();
    let link = w.stellarator_link(a).unwrap();
    assert!(link.dialing && link.peer.is_none() && link.link.player == P2);
    assert_eq!(link.link.address, address(FAR_ADDRESS));
    assert_eq!(link.link.opens, w.tick() + DIAL);
    assert_eq!(dial(w, P3, a, HOME_ADDRESS), Err(SimError::StellaratorBusy));
    assert!(w.stellarator_book(P2).is_empty());
    wait(w, DIAL);
    // The far system's only stellarator answered.
    let link = w.stellarator_link(a).unwrap();
    assert!(link.dialing && link.peer == Some(b) && link.link.is_open(w.tick()));
    let back = w.stellarator_link(b).unwrap();
    assert!(!back.dialing && back.peer == Some(a));
    assert_eq!(w.stellarator_book(P2), vec![(address(FAR_ADDRESS), 2)]);
    assert!(w.stellarator_book(P3).is_empty());
    assert_eq!(dial(w, P3, b, HOME_ADDRESS), Err(SimError::StellaratorBusy));
    // Only the player that dialed closes it, from the dialing side.
    assert_eq!(close(w, P3, a), Err(SimError::NotYourLink));
    assert_eq!(close(w, P2, b), Err(SimError::NotYourLink));
    assert_eq!(close(w, P2, c), Err(SimError::NoLink));
    // Travel is one way; spacecraft do not pass; nothing harms a stellarator.
    assert_eq!(go_through(w, first, b), Err(SimError::StellaratorReceiving));
    assert_eq!(go_through(w, craft, a), Err(SimError::CannotGoThrough));
    let attack = w.submit(Command {
        executor: first,
        target_entity: Some(a),
        ..command(P2, "attack")
    });
    assert_eq!(attack.map(|_| ()), Err(SimError::InvalidAttackTarget));
    go_through(w, first, a).unwrap();
    // The unit walks up to the stellarator, then comes out beside the far one.
    let mut arrived = false;
    for _ in 0..600 {
        w.step();
        if w.entity(first).unwrap().pos.body == FAR {
            arrived = true;
            break;
        }
    }
    assert!(arrived, "through the stellarator");
    let out = w.entity(first).unwrap().pos;
    let ring = w.entity(b).unwrap().pos;
    let geo = w.geo(FAR);
    assert!(geo.within(out, ring, 4_000 + 4_000));
    // In front of it: the far stellarator faces 0, its front along +y.
    assert!(out.y > ring.y + 3_000, "{out:?} beside {ring:?}");
    assert!(w.entity(first).unwrap().orders.is_empty());
    // The other unit reached the idle stellarator and gave up.
    wait(w, 1500);
    let e = w.entity(second).unwrap();
    assert!(
        e.orders.is_empty(),
        "{:?} {:?}",
        e.pos,
        e.orders.front().map(|o| (&o.status, o.progress_ticks))
    );
    assert_eq!(w.entity(second).unwrap().pos.body, HOME);
}

/// The link closes by itself after its time; the far side dials home and one of the two home
/// stellarators answers, and its player closes it; an address with no stellarator gives no
/// answer; a player dials its own system's other stellarator.
fn closing(w: &mut World, [a, b, c]: [EntityId; 3]) {
    let closes = w.stellarator_link(a).unwrap().link.closes;
    assert_eq!(closes - w.stellarator_link(a).unwrap().link.opens, 6_000);
    // Open through the tick before it closes; the step of that tick closes it.
    wait(w, closes - w.tick());
    assert!(w.stellarator_link(a).is_some());
    w.step();
    assert!(w.stellarator_link(a).is_none() && w.stellarator_link(b).is_none());
    dial(w, P3, b, HOME_ADDRESS).unwrap();
    wait(w, DIAL);
    let peer = w.stellarator_link(b).and_then(|l| l.peer).unwrap();
    assert!(peer == a || peer == c);
    assert_eq!(
        w.stellarator_link(peer).map(|l| (l.peer, l.dialing)),
        Some((Some(b), false))
    );
    close(w, P3, b).unwrap();
    assert!(w.stellarator_link(b).is_none() && w.stellarator_link(peer).is_none());
    // Nothing stands at ZZZ: the dial ends with no answer and the stellarator is idle again.
    dial(w, P3, b, "ZZZ").unwrap();
    wait(w, DIAL - 1);
    assert!(w.stellarator_link(b).is_some());
    w.step();
    assert!(w.stellarator_link(b).is_none());
    assert_eq!(w.stellarator_book(P3), vec![(address(HOME_ADDRESS), 1)]);
    // Its own system: from one home stellarator to the other.
    dial(w, P2, c, HOME_ADDRESS).unwrap();
    wait(w, DIAL);
    assert_eq!(w.stellarator_link(c).and_then(|l| l.peer), Some(a));
    assert_eq!(
        w.stellarator_book(P2),
        vec![(address(HOME_ADDRESS), 1), (address(FAR_ADDRESS), 2)]
    );
}

#[test]
fn the_seed_has_the_owner_s_numbers() {
    let db = build_rules_db(
        include_str!("../../../db/schema.sql"),
        include_str!("../../../db/seed.sql"),
    )
    .unwrap();
    let rules = Rules::load(&db).unwrap();
    for (key, value) in [
        ("ascended.stellarator_cooldown", 0),
        ("stellarator.link_days", 2),
        ("stellarator.dial_ticks", 100),
    ] {
        assert_eq!(rules.constant(key), Some(value), "{key}");
    }
    for kind in [
        PLACE_STELLARATOR,
        DIAL_STELLARATOR,
        CLOSE_STELLARATOR,
        GO_THROUGH,
    ] {
        assert!(rules.order_kinds.contains_key(kind));
    }
    let ring = rules.id_of("bld.stellarator").unwrap();
    let et = &rules.entity_types[&ring];
    assert_eq!((et.footprint_w, et.footprint_h), (8, 8));
    let opening = et.stellarator.unwrap();
    assert_eq!(
        (opening.opening_radius, opening.opening_height),
        (2900, 2000)
    );
}

#[test]
fn stellarators_place_dial_carry_and_close_deterministically() {
    let run = || {
        let mut w = world();
        let rings = placed(&mut w);
        travel(&mut w, rings);
        closing(&mut w, rings);
        w.hash()
    };
    assert_eq!(run(), run());
}

/// A good ascended world with no wait, as the seed has it (task 254).
fn good_world() -> World {
    let mut w = world_with(rules_with(0));
    w.submit(command(P1, Side::Good.order_kind())).unwrap();
    w.step();
    w
}

#[test]
fn a_stellarator_goes_on_any_habitable_planet_at_once_one_after_another() {
    let mut w = good_world();
    // The far planet is another player's, never visited, never terraformed by player one.
    assert_eq!(w.good_progress(P1).unwrap().terraformed, 0);
    let first = place(&mut w, P1, Pos::on(FAR, 0, 12_000, 12_000)).unwrap();
    // Home worlds count too, and the next one needs no wait.
    let second = place(&mut w, P1, Pos::on(FAR, 0, 20_000, 12_000)).unwrap();
    let third = place(&mut w, P1, Pos::on(HOME, 0, 12_000, 12_000)).unwrap();
    assert_eq!(w.good_progress(P1).unwrap().stellarator_ready, w.tick());
    assert_eq!(w.stellarators().count(), 3);
    assert!([first, second, third].iter().all(|r| w.is_stellarator(*r)));
    // Never a system's plane (the Empyrean's, a star's), never on a planet by anyone else.
    let plane = w.body_position(w.space_of(1).unwrap()).unwrap();
    assert_eq!(place(&mut w, P1, plane), Err(SimError::NoStellaratorSite));
    assert_eq!(
        place(&mut w, P2, Pos::on(HOME, 0, 5_000, 5_000)),
        Err(SimError::OrdersClosed)
    );
}

#[test]
fn a_placed_stellarator_s_address_is_in_the_placer_s_book_at_once() {
    let mut w = good_world();
    assert!(w.stellarators.book.is_empty());
    place(&mut w, P1, Pos::on(FAR, 0, 12_000, 12_000)).unwrap();
    assert_eq!(
        w.stellarators.book[&P1],
        [address(FAR_ADDRESS)].into_iter().collect()
    );
    place(&mut w, P1, Pos::on(HOME, 0, 12_000, 12_000)).unwrap();
    assert_eq!(w.stellarators.book[&P1].len(), 2);
    // Nobody else's book gets it.
    assert!(!w.stellarators.book.contains_key(&P2));
}

#[test]
fn stellarators_are_named_for_their_planet_and_numbered_from_the_second() {
    let mut w = good_world();
    let a = place(&mut w, P1, Pos::on(FAR, 0, 12_000, 12_000)).unwrap();
    let b = place(&mut w, P1, Pos::on(FAR, 0, 20_000, 12_000)).unwrap();
    let h = place(&mut w, P1, Pos::on(HOME, 0, 12_000, 12_000)).unwrap();
    let c = place(&mut w, P1, Pos::on(FAR, 0, 4_000, 4_000)).unwrap();
    assert_eq!(w.stellarator_name(a).as_deref(), Some("Body 5"));
    assert_eq!(w.stellarator_name(b).as_deref(), Some("Body 5 2"));
    assert_eq!(w.stellarator_name(c).as_deref(), Some("Body 5 3"));
    assert_eq!(w.stellarator_name(h).as_deref(), Some("Body 2"));
    assert_eq!(w.stellarator_name(EntityId(1)), None);
    assert_eq!(
        w.stellarator_names_at(address(FAR_ADDRESS)),
        vec![
            (a, "Body 5".to_owned()),
            (b, "Body 5 2".to_owned()),
            (c, "Body 5 3".to_owned())
        ]
    );
    assert_eq!(
        w.stellarator_names_at(address(HOME_ADDRESS)),
        vec![(h, "Body 2".to_owned())]
    );
    assert!(w.stellarator_names_at(address("123")).is_empty());
    // An earlier one going leaves the numbers of the others, and the next takes the next number.
    w.despawn(a).unwrap();
    w.step();
    assert_eq!(w.stellarator_name(b).as_deref(), Some("Body 5 2"));
    let d = place(&mut w, P1, Pos::on(FAR, 0, 4_000, 20_000)).unwrap();
    assert_eq!(w.stellarator_name(d).as_deref(), Some("Body 5 4"));
    // The names survive a save and a load.
    let restored = World::restore(Arc::clone(&w.rules), w.snapshot()).unwrap();
    assert_eq!(restored.hash(), w.hash());
    for ring in [b, c, d, h] {
        assert_eq!(restored.stellarator_name(ring), w.stellarator_name(ring));
    }
}

#[test]
fn placing_without_a_wait_is_deterministic() {
    let run = || {
        let mut w = good_world();
        place(&mut w, P1, Pos::on(FAR, 0, 12_000, 12_000)).unwrap();
        place(&mut w, P1, Pos::on(FAR, 0, 20_000, 12_000)).unwrap();
        place(&mut w, P1, Pos::on(HOME, 0, 12_000, 12_000)).unwrap();
        w.hash()
    };
    assert_eq!(run(), run());
}

#[test]
fn a_restored_world_keeps_its_link_and_travellers() {
    let mut w = world();
    let rings = placed(&mut w);
    let [a, _, _] = rings;
    dial(&mut w, P2, a, FAR_ADDRESS).unwrap();
    for unit in units(&w, P2) {
        go_through(&mut w, unit, a).unwrap();
    }
    wait(&mut w, 5);
    // Restored while it dials (no stellarator chosen yet) and once the link is open.
    let mut restored = World::restore(Arc::clone(&w.rules), w.snapshot()).unwrap();
    assert_eq!(restored.hash(), w.hash());
    assert_eq!(restored.stellarator_link(a), w.stellarator_link(a));
    wait(&mut w, DIAL);
    wait(&mut restored, DIAL);
    assert_eq!(restored.hash(), w.hash());
    let mut restored = World::restore(Arc::clone(&w.rules), w.snapshot()).unwrap();
    assert_eq!(restored.hash(), w.hash());
    assert_eq!(restored.stellarator_book(P2), w.stellarator_book(P2));
    wait(&mut w, 600);
    wait(&mut restored, 600);
    assert_eq!(restored.hash(), w.hash());
    // Both spearmen of player two are through.
    assert!(
        units(&w, P2)
            .iter()
            .all(|u| w.entity(*u).unwrap().pos.body == FAR)
    );
    let again = World::restore(Arc::clone(&w.rules), w.snapshot()).unwrap();
    assert_eq!(again.hash(), w.hash());
    assert_eq!(again.stellarators().count(), 3);
}

#[test]
fn a_unit_waits_while_the_stellarator_dials() {
    let mut w = world();
    let [a, _, _] = placed(&mut w);
    let spearman = w.rules.id_of("unit.spearman").unwrap();
    // A unit right beside the stellarator, sent through as dialing begins: it waits there.
    let unit = w
        .spawn(spearman, P2, Pos::on(HOME, 0, 7_500, 12_500))
        .unwrap();
    dial(&mut w, P2, a, FAR_ADDRESS).unwrap();
    let opens = w.stellarator_link(a).unwrap().link.opens;
    go_through(&mut w, unit, a).unwrap();
    wait(&mut w, DIAL - 2);
    assert!(w.tick() < opens);
    let e = w.entity(unit).unwrap();
    assert_eq!(e.pos.body, HOME);
    assert_eq!(
        e.orders.front().map(|o| o.status.clone()),
        Some(OrderStatus::Active)
    );
    wait(&mut w, 3);
    assert_eq!(w.entity(unit).unwrap().pos.body, FAR);
}

#[test]
fn a_stellarator_on_a_destroyed_planet_is_forgotten() {
    let mut w = world();
    let [a, b, _] = placed(&mut w);
    dial(&mut w, P2, a, FAR_ADDRESS).unwrap();
    wait(&mut w, DIAL);
    // Taken out with its planet (as the evil's power does), the far one and its link go.
    w.despawn(b).unwrap();
    w.step();
    assert!(!w.is_stellarator(b));
    assert!(w.stellarator_link(a).is_none());
    assert_eq!(w.stellarators().count(), 2);
}

#[test]
fn addresses_are_quantised_positions_and_unique() {
    assert_eq!(address("000").0, 0);
    assert_eq!(address("zzz").0, crate::ADDRESS_COUNT - 1);
    assert_eq!(address("1A0").to_string(), "1A0");
    assert_eq!(address("1A0").0, 1296 + 10 * 36);
    assert!(StellaratorAddress::parse("0000").is_none());
    let mut w = world();
    let book = |w: &World| w.stellarator_addresses().into_iter().collect::<Vec<_>>();
    assert_eq!(
        book(&w),
        vec![(1, address(HOME_ADDRESS)), (2, address(FAR_ADDRESS))]
    );
    // Two systems on one code: the lower id keeps it, the other takes the next free one.
    w.universe.systems[1].x = 0;
    assert_eq!(book(&w), vec![(1, address("000")), (2, address("001"))]);
}

#[test]
fn every_stellarator_of_a_system_may_answer() {
    let mut w = world();
    let [a, b, c] = placed(&mut w);
    let mut answered = std::collections::BTreeSet::new();
    for _ in 0..16 {
        dial(&mut w, P3, b, HOME_ADDRESS).unwrap();
        wait(&mut w, DIAL);
        answered.insert(w.stellarator_link(b).and_then(|l| l.peer).unwrap());
        close(&mut w, P3, b).unwrap();
    }
    assert_eq!(answered, [a, c].into_iter().collect());
    // A busy stellarator does not answer: with one home stellarator dialing, the other does.
    dial(&mut w, P2, a, "ZZZ").unwrap();
    dial(&mut w, P3, b, HOME_ADDRESS).unwrap();
    wait(&mut w, DIAL);
    assert_eq!(w.stellarator_link(b).and_then(|l| l.peer), Some(c));
}

#[test]
fn the_survey_and_ascension_show_every_address_with_a_stellarator() {
    let mut w = world();
    assert!(w.stellarator_book(P1).is_empty());
    let [_, b, _] = placed(&mut w);
    // The ascended player has every technology; the others find addresses by dialing.
    assert_eq!(
        w.stellarator_book(P1),
        vec![(address(HOME_ADDRESS), 1), (address(FAR_ADDRESS), 2)]
    );
    assert!(w.stellarator_book(P3).is_empty());
    let survey = w.rules.id_of("tech.stellarator_survey").unwrap();
    w.players.get_mut(&P3).unwrap().techs.insert(survey, 1);
    assert!(w.stellarator_surveyed(P3));
    assert_eq!(w.stellarator_book(P3).len(), 2);
    // With the far stellarator gone, its system has none and leaves the surveyed book.
    w.despawn(b).unwrap();
    w.step();
    assert_eq!(w.stellarator_book(P3), vec![(address(HOME_ADDRESS), 1)]);
}
