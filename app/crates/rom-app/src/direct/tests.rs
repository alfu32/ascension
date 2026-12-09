// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Tests of direct control (tasks 200 and 201).

use super::*;
use crate::selection::PLAYER;
use rom_match::{Entry, Journal, MatchCore, ScriptSetup};

/// A small planet: player one's rifleman stands south of its city, player two's six tiles
/// farther south; no computer players.
const SCENE: &str = "0 place 1 unit.rifleman @0,6\n0 place 2 unit.rifleman @0,12\n";

fn settings() -> rom_match::MatchSettings {
    settings_of(SCENE)
}

/// A small planet with `scene` placed and no computer players.
fn settings_of(scene: &str) -> rom_match::MatchSettings {
    let options = crate::args::Options {
        sphere: Some(64),
        single_planet: true,
        players: 2,
        no_ai: true,
        ..crate::args::Options::default()
    };
    options.match_settings(ScriptSetup::scan(scene).expect("scene"))
}

fn rifleman_of(world: &World, owner: u32) -> EntityId {
    unit_of(world, owner, "unit.rifleman")
}

/// The scene's unit of `key` that `owner` has (the test picks it by key; the code never does).
fn unit_of(world: &World, owner: u32, key: &str) -> EntityId {
    let rules = world.rules();
    world
        .entities()
        .find(|e| e.owner == PlayerId(owner) && rules.def(e.type_id).key == key)
        .expect("the scene's unit")
        .id
}

/// A control session as a person plays it, sample by sample: the keys, the view and the presses
/// so far. The view first looks to the right of the line from `me` to `foe`, the pointer turns
/// it toward `foe` while W is held, then the person fires and strafes.
fn session(world: &World, me: EntityId, foe: EntityId) -> Vec<(u64, Steer)> {
    let at = world.entity(me).unwrap().pos;
    let toward = per_mille(world.vector(at, world.entity(foe).unwrap().pos).unwrap()).unwrap();
    let forward = (toward.0 as i32, toward.1 as i32);
    // The right of a view, as the render thread sends it (x east, y south: a quarter turn).
    let right_of = |f: (i32, i32)| (-f.1, f.0);
    let side = right_of(forward);
    let sample = |keys: [bool; 4], forward: (i32, i32), shots, aim_entity| Steer {
        entity: me.0,
        face: at.face,
        forward,
        right: right_of(forward),
        keys,
        aim: forward,
        aim_entity,
        aim_ground: None,
        aim_body: None,
        shots,
        uses: 0,
        lands: 0,
        lifts: 0,
        pilot: false,
    };
    let w = [true, false, false, false];
    let d = [false, false, false, true];
    let none = [false; 4];
    let mut samples = vec![(10, sample(w, side, 0, None))];
    for (i, tick) in (14..60).step_by(3).enumerate() {
        let t = (i as f64 + 1.0) / 16.0;
        let mix = |a: i32, b: i32| (f64::from(a) * (1.0 - t) + f64::from(b) * t) as i32;
        samples.push((
            tick,
            sample(w, (mix(side.0, forward.0), mix(side.1, forward.1)), 0, None),
        ));
    }
    samples.extend([
        (62, sample(none, forward, 0, None)),
        // Fire at the enemy in the sights, then once more with nothing aimed at.
        (70, sample(none, forward, 1, Some(foe.0))),
        (71, sample(none, forward, 2, None)),
        (90, sample(d, forward, 2, None)),
        (130, sample(none, forward, 2, None)),
    ]);
    samples
}

/// What a session played: the orders given with their ticks, each tick's journal, how far the
/// unit went each tick (milli-tiles), the way it faced after each tick and the final hash.
struct Played {
    given: Vec<(u64, Command)>,
    journals: Vec<Journal>,
    steps: Vec<u64>,
    facings: Vec<u16>,
    hash: u64,
}

/// Plays `samples` on a leader for `ticks` ticks.
fn play(samples: &[(u64, Steer)], ticks: u64) -> Played {
    play_on(SCENE, "unit.rifleman", samples, ticks)
}

/// Plays `samples` with player one's unit of `key` in `scene` under control.
fn play_on(scene: &str, key: &str, samples: &[(u64, Steer)], ticks: u64) -> Played {
    play_with(settings_of(scene), key, samples, ticks)
}

/// Plays `samples` with player one's unit of `key` in the match of `settings` under control.
fn play_with(
    settings: rom_match::MatchSettings,
    key: &str,
    samples: &[(u64, Steer)],
    ticks: u64,
) -> Played {
    let mut core: MatchCore = settings.build().expect("leader").leader();
    let me = unit_of(core.world(), 1, key);
    let mut control = DirectControl::default();
    control.enter(core.world(), PLAYER, me).expect("control");
    let (mut given, mut journals, mut steps) = (Vec::new(), Vec::new(), Vec::new());
    let mut facings = Vec::new();
    for _ in 0..ticks {
        let tick = core.world().tick();
        for (_, steer) in samples.iter().filter(|(at, _)| *at == tick) {
            // The render thread sends its samples in the frame of the face the unit is on.
            let face = core.world().entity(me).map_or(steer.face, |e| e.pos.face);
            control.steer(Steer {
                face,
                ..steer.clone()
            });
        }
        let turned = control.turn(&mut OrderSink::Lead(core.world_mut()), PLAYER);
        given.extend(turned.given.into_iter().map(|c| (tick, c)));
        let before = core.world().entity(me).map(|e| e.pos);
        journals.push(core.lead(Vec::new()).journal);
        let after = core.world().entity(me).map(|e| e.pos);
        let step = before
            .zip(after)
            .and_then(|(b, a)| core.world().distance(b, a));
        steps.push(step.unwrap_or(0));
        facings.push(core.world().entity(me).map_or(0, |e| e.facing));
    }
    Played {
        given,
        journals,
        steps,
        facings,
        hash: core.world().hash(),
    }
}

#[test]
fn a_scripted_session_gives_the_same_orders_and_replays_from_the_journal() {
    let probe = settings().build().expect("probe").leader();
    let (me, foe) = (rifleman_of(probe.world(), 1), rifleman_of(probe.world(), 2));
    let samples = session(probe.world(), me, foe);
    let Played {
        given,
        journals,
        steps,
        hash,
        ..
    } = play(&samples, 160);
    // The same input gives the same orders and the same world.
    let again = play(&samples, 160);
    assert_eq!(given, again.given);
    assert_eq!(hash, again.hash);
    // While a key is held the renewed moves never let the unit stand still a tick (no
    // stutter), and it stands once the keys are let go.
    for tick in (11..62).chain(91..130) {
        assert!(steps[tick] > 0, "stood still at tick {tick}: {steps:?}");
    }
    assert!(steps[64..70].iter().all(|s| *s == 0), "{steps:?}");
    let kinds: Vec<&str> = given.iter().map(|(_, c)| c.kind.as_str()).collect();
    for kind in ["move", "stop", "attack"] {
        assert!(kinds.contains(&kind), "no {kind} in {kinds:?}");
    }
    assert!(
        given
            .iter()
            .all(|(_, c)| c.player == PLAYER && c.executor == me)
    );
    // The attack went to the enemy in the sights.
    assert!(
        given
            .iter()
            .any(|(_, c)| c.kind == "attack" && c.target_entity == Some(foe))
    );
    // Every order is in the journal, and a follower of the journal has the leader's world.
    let journaled = journals
        .iter()
        .flat_map(|j| &j.entries)
        .filter(|e| matches!(e, Entry::Order(_)))
        .count();
    assert_eq!(journaled, given.len());
    let mut follower = settings().build().expect("follower").follower();
    for journal in &journals {
        follower.follow(journal).expect("in step");
    }
    assert_eq!(follower.world().hash(), hash);
}

#[test]
fn the_order_rate_stays_under_the_ceiling() {
    let probe = settings().build().expect("probe").leader();
    let (me, foe) = (rifleman_of(probe.world(), 1), rifleman_of(probe.world(), 2));
    let at = probe.world().entity(me).unwrap().pos;
    // The worst case: the view turns every tick while the keys change, and the fire button is
    // pressed every other tick.
    let mut samples = Vec::new();
    for tick in 5..205_u64 {
        let angle = tick as f64 * 0.4;
        let f = ((angle.cos() * 1000.0) as i32, (angle.sin() * 1000.0) as i32);
        samples.push((
            tick,
            Steer {
                entity: me.0,
                face: at.face,
                forward: f,
                right: (-f.1, f.0),
                keys: [true, false, tick % 2 == 0, false],
                aim: f,
                aim_entity: Some(foe.0),
                aim_ground: None,
                aim_body: None,
                shots: (tick / 2) as u32,
                uses: 0,
                lands: 0,
                lifts: 0,
                pilot: false,
            },
        ));
    }
    let given = play(&samples, 210).given;
    assert!(given.len() > 10, "{}", given.len());
    // No two orders closer than the gap, so no game second holds more than the ceiling.
    for pair in given.windows(2) {
        assert!(pair[1].0 - pair[0].0 >= ORDER_GAP, "{pair:?}");
    }
    for start in 0..210 {
        let in_second = given
            .iter()
            .filter(|(t, _)| (start..start + 20).contains(t))
            .count() as u64;
        assert!(in_second <= ORDERS_PER_SECOND, "{in_second} at {start}");
    }
}

#[test]
fn control_takes_one_own_ground_unit_and_ends_with_it() {
    let mut core = settings().build().expect("leader").leader();
    let (me, foe) = (rifleman_of(core.world(), 1), rifleman_of(core.world(), 2));
    let world = core.world();
    assert_eq!(
        view_for(world, PLAYER, world.entity(me).unwrap()),
        Some(DriveView::FirstPerson),
        "a soldier is seen at its eyes"
    );
    assert_eq!(view_for(world, PLAYER, world.entity(foe).unwrap()), None);
    let city = world
        .entities()
        .find(|e| e.owner == PLAYER && world.rules().entity_types[&e.type_id].movement.is_none())
        .unwrap()
        .id;
    let mut control = DirectControl::default();
    assert!(control.enter(world, PLAYER, city).is_err());
    assert!(control.enter(world, PLAYER, foe).is_err());
    control.enter(world, PLAYER, me).unwrap();
    let hud = control.hud(world, PLAYER).expect("the unit's panel");
    assert_eq!(hud.entity, me.0);
    assert!(hud.reload_pct.is_some() && !hud.hints.is_empty());
    // A sample for another unit is not taken.
    control.steer(Steer {
        entity: foe.0,
        shots: 3,
        ..Steer::default()
    });
    assert_eq!(control.shots, 0);
    // Once the unit is gone the session ends and says so.
    core.world_mut().despawn(me).unwrap();
    let turned = control.turn(&mut OrderSink::Lead(core.world_mut()), PLAYER);
    assert!(turned.notice.is_some() && control.unit().is_none());
}

/// An aircraft in the air: W opens the throttle and the view steers it, S closes it, the
/// ability key lands it and, landed, takes it up again; the session replays from the journal.
#[test]
fn an_aircraft_flies_where_the_view_looks_lands_and_takes_off() {
    // Well inside the city's face, so the whole flight keeps to one face's frame.
    const AIR: &str = "0 place 1 unit.jet_fighter @-25,-25\n0 place 2 unit.rifleman @0,40\n";
    let probe = settings_of(AIR).build().expect("probe").leader();
    let world = probe.world();
    let me = unit_of(world, 1, "unit.jet_fighter");
    let jet = world.entity(me).unwrap();
    assert_eq!(view_for(world, PLAYER, jet), Some(DriveView::Flight));
    let face = jet.pos.face;
    let sample = |keys: [bool; 4], forward: (i32, i32), uses| Steer {
        entity: me.0,
        face,
        forward,
        right: (-forward.1, forward.0),
        keys,
        aim: forward,
        aim_entity: None,
        aim_ground: None,
        aim_body: None,
        shots: 0,
        uses,
        lands: 0,
        lifts: 0,
        pilot: false,
    };
    let (w, s, none) = (
        [true, false, false, false],
        [false, true, false, false],
        [false; 4],
    );
    let mut samples = vec![
        (5, sample(w, (1000, 0), 0)),
        (8, sample(none, (1000, 0), 0)),
    ];
    // The view swings round a quarter turn while the throttle stays open.
    for (i, tick) in (20..80).step_by(5).enumerate() {
        let a = (i as f64 + 1.0) / 12.0 * std::f64::consts::FRAC_PI_2;
        let f = ((a.cos() * 1000.0) as i32, (a.sin() * 1000.0) as i32);
        samples.push((tick, sample(none, f, 0)));
    }
    samples.extend([
        (100, sample(s, (0, 1000), 0)),
        (103, sample(none, (0, 1000), 0)),
        (120, sample(none, (0, 1000), 1)),
        // Landed, the ability key takes it up again.
        (330, sample(none, (0, 1000), 2)),
    ]);
    let played = play_on(AIR, "unit.jet_fighter", &samples, 360);
    let kinds: Vec<&str> = played.given.iter().map(|(_, c)| c.kind.as_str()).collect();
    assert_eq!(kinds.first(), Some(&"move"), "{kinds:?}");
    assert!(
        kinds.iter().filter(|k| **k == "move").count() >= 3,
        "the turning view renews the flight: {kinds:?}"
    );
    let stop = kinds
        .iter()
        .position(|k| *k == "stop")
        .expect("S closes the throttle");
    let land = stop
        + kinds[stop..]
            .iter()
            .position(|k| *k == "land")
            .expect("lands");
    assert!(kinds[land..].contains(&"lift"), "{kinds:?}");
    // The moves follow the view: the last one before the stop heads mostly south (+y).
    let (_, last_move) = played.given[..stop]
        .iter()
        .rev()
        .find(|(_, c)| c.kind == "move")
        .unwrap();
    let start = world.entity(me).unwrap().pos;
    let goal = last_move.target_pos.unwrap();
    assert_eq!(goal.face, start.face);
    assert!(
        goal.y - start.y > (goal.x - start.x).abs() / 2,
        "{start:?} {goal:?}"
    );
    // It flew steadily: no tick without headway between the first move and the stop.
    let (first, closed) = (played.given[0].0 as usize, played.given[stop].0 as usize);
    assert!(
        played.steps[first + 1..closed].iter().all(|s| *s > 0),
        "{:?}",
        played.steps
    );
    let mut follower = settings_of(AIR).build().expect("follower").follower();
    for journal in &played.journals {
        follower.follow(journal).expect("in step");
    }
    assert_eq!(follower.world().hash(), played.hash);
}

/// Task 202: with the throttle open and the view held still, the renewed moves keep the jet
/// flying every tick, so it never reaches its point and falls idle (which the renderer would
/// draw circling); once the throttle closes it holds its heading.
#[test]
fn an_open_throttle_keeps_the_jet_flying_and_a_closed_one_holds_its_heading() {
    const AIR: &str = "0 place 1 unit.jet_fighter @-25,-25\n0 place 2 unit.rifleman @0,40\n";
    let probe = settings_of(AIR).build().expect("probe").leader();
    let me = unit_of(probe.world(), 1, "unit.jet_fighter");
    let sample = |keys: [bool; 4]| Steer {
        entity: me.0,
        face: 0,
        forward: (1000, 0),
        right: (0, 1000),
        keys,
        aim: (1000, 0),
        aim_entity: None,
        aim_ground: None,
        aim_body: None,
        shots: 0,
        uses: 0,
        lands: 0,
        lifts: 0,
        pilot: false,
    };
    let (w, s, none) = (
        [true, false, false, false],
        [false, true, false, false],
        [false; 4],
    );
    let samples = [
        (5, sample(w)),
        (8, sample(none)),
        // Six seconds east: about 24 tiles, on the face it starts on.
        (120, sample(s)),
        (123, sample(none)),
    ];
    let played = play_on(AIR, "unit.jet_fighter", &samples, 180);
    let kinds: Vec<&str> = played.given.iter().map(|(_, c)| c.kind.as_str()).collect();
    let stop = kinds
        .iter()
        .position(|k| *k == "stop")
        .expect("S closes it");
    assert!(kinds[..stop].iter().all(|k| *k == "move"), "{kinds:?}");
    assert!(stop >= 4, "renewed on the way: {kinds:?}");
    let (first, closed) = (played.given[0].0 as usize, played.given[stop].0 as usize);
    assert!(
        played.steps[first + 1..closed].iter().all(|s| *s > 0),
        "{:?}",
        played.steps
    );
    assert!(
        played.facings[closed + 3..]
            .windows(2)
            .all(|w| w[0] == w[1]),
        "{:?}",
        played.facings
    );
}

/// Task 201: a corvette of each player in the plane of player one's home system, in the Age of
/// Galactic War, in a universe match without computer players.
const SPACE: &str = "0 grant-age age.galactic\n0 place-space 1 unit.corvette 52,-9\n\
                     0 place-space 2 unit.corvette 66,-4\n";

fn space_settings() -> rom_match::MatchSettings {
    let options = crate::args::Options {
        universe: true,
        seed: 1,
        players: 2,
        no_ai: true,
        ..crate::args::Options::default()
    };
    options.match_settings(ScriptSetup::scan(SPACE).expect("scene"))
}

/// A ship's control session: W opens the thrust with the view to the side of the enemy; the
/// pointer swings the view toward it; S closes the thrust; the person fires on the ship in the
/// sights, then once more with nothing under the reticle, and sends the ship to hold station at
/// `body`.
fn ship_session(world: &World, me: EntityId, foe: EntityId, body: u32) -> Vec<(u64, Steer)> {
    let at = world.entity(me).unwrap().pos;
    let toward = per_mille(world.vector(at, world.entity(foe).unwrap().pos).unwrap()).unwrap();
    let forward = (toward.0 as i32, toward.1 as i32);
    let side = (forward.1, -forward.0);
    let sample = |keys: [bool; 4], forward: (i32, i32), shots, uses, aim_entity| Steer {
        entity: me.0,
        face: at.face,
        forward,
        right: (-forward.1, forward.0),
        keys,
        aim: forward,
        aim_entity,
        aim_ground: None,
        aim_body: (uses > 0).then_some(body),
        shots,
        uses,
        lands: 0,
        lifts: 0,
        pilot: false,
    };
    let (w, s, none) = (
        [true, false, false, false],
        [false, true, false, false],
        [false; 4],
    );
    let mut samples = vec![
        (5, sample(w, side, 0, 0, None)),
        (7, sample(none, side, 0, 0, None)),
    ];
    for (i, tick) in (10..50).step_by(4).enumerate() {
        let t = (i as f64 + 1.0) / 10.0;
        let mix = |a: i32, b: i32| (f64::from(a) * (1.0 - t) + f64::from(b) * t) as i32;
        samples.push((
            tick,
            sample(
                none,
                (mix(side.0, forward.0), mix(side.1, forward.1)),
                0,
                0,
                None,
            ),
        ));
    }
    samples.extend([
        (52, sample(s, forward, 0, 0, None)),
        (54, sample(none, forward, 0, 0, None)),
        (60, sample(none, forward, 1, 0, Some(foe.0))),
        (70, sample(none, forward, 2, 0, None)),
        (90, sample(none, forward, 2, 1, None)),
    ]);
    samples
}

/// The body of the ship's system nearest to it, not its star.
fn nearest_body(world: &World, ship: EntityId) -> u32 {
    let at = world.entity(ship).unwrap().pos;
    let system = world.system_space(at.body).expect("in a system's plane");
    world
        .bodies()
        .iter()
        .filter(|b| b.system == system && b.kind != rom_rules::BodyKind::Star)
        .filter_map(|b| Some((at.distance(world.body_position(b.id)?), b.id.0)))
        .min()
        .expect("a body")
        .1
}

/// Task 201: a spaceship in its system's plane is taken under control with the space camera,
/// flies where the view looks while the thrust is open, fires on the ship in the sights, holds
/// when the thrust closes and holds station at a body; the same input gives the same orders and
/// the session replays from the journal to the same world.
#[test]
fn a_spaceship_flies_fires_and_holds_station_in_its_system() {
    let probe = space_settings().build().expect("probe").leader();
    let world = probe.world();
    let me = unit_of(world, 1, "unit.corvette");
    let foe = unit_of(world, 2, "unit.corvette");
    assert_eq!(
        view_for(world, PLAYER, world.entity(me).unwrap()),
        Some(DriveView::Space),
        "a ship in its system's plane gets the space camera"
    );
    assert_eq!(view_for(world, PLAYER, world.entity(foe).unwrap()), None);
    let body = nearest_body(world, me);
    let samples = ship_session(world, me, foe, body);
    let played = play_with(space_settings(), "unit.corvette", &samples, 120);
    let again = play_with(space_settings(), "unit.corvette", &samples, 120);
    assert_eq!(played.given, again.given);
    assert_eq!(played.hash, again.hash);
    let kinds: Vec<&str> = played.given.iter().map(|(_, c)| c.kind.as_str()).collect();
    assert_eq!(kinds.first(), Some(&"move"), "{kinds:?}");
    assert!(
        kinds.iter().filter(|k| **k == "move").count() >= 3,
        "the turning view renews the flight: {kinds:?}"
    );
    let stop = kinds.iter().position(|k| *k == "stop").expect("S stops it");
    let attack = kinds.iter().position(|k| *k == "attack").expect("fires");
    let orbit = kinds
        .iter()
        .position(|k| *k == "orbit")
        .expect("holds station");
    assert!(stop < attack && attack < orbit, "{kinds:?}");
    assert!(
        played
            .given
            .iter()
            .any(|(_, c)| c.kind == "attack" && c.target_entity == Some(foe))
    );
    let start = world.entity(me).unwrap().pos;
    for (_, command) in &played.given {
        assert!(command.player == PLAYER && command.executor == me);
        // Every point it is sent to lies in its system's plane.
        if let Some(goal) = command.target_pos {
            assert_eq!(goal.body, start.body);
        }
    }
    let marker = world.body_marker(rom_sim::BodyId(body));
    assert!(
        played
            .given
            .iter()
            .any(|(_, c)| c.kind == "orbit" && c.target_entity == marker)
    );
    // It flew steadily while the thrust was open, and held once it closed.
    let first = played.given[0].0 as usize;
    let closed = played.given[stop].0 as usize;
    assert!(
        played.steps[first + 1..closed].iter().all(|s| *s > 0),
        "{:?}",
        played.steps
    );
    assert!(
        played.steps[closed + 3..60].iter().all(|s| *s == 0),
        "{:?}",
        played.steps
    );
    // Held, it does not turn either (task 202).
    assert!(
        played.facings[closed + 3..60]
            .windows(2)
            .all(|w| w[0] == w[1]),
        "{:?}",
        played.facings
    );
    let journaled = played
        .journals
        .iter()
        .flat_map(|j| &j.entries)
        .filter(|e| matches!(e, Entry::Order(_)))
        .count();
    assert_eq!(journaled, played.given.len());
    let mut follower = space_settings().build().expect("follower").follower();
    for journal in &played.journals {
        follower.follow(journal).expect("in step");
    }
    assert_eq!(follower.world().hash(), played.hash);
}

/// Task 201: a ship's session keeps under the ceiling of orders a second, however fast the view
/// turns and the buttons are pressed.
#[test]
fn a_spaceship_session_stays_under_the_ceiling() {
    let probe = space_settings().build().expect("probe").leader();
    let world = probe.world();
    let (me, foe) = (
        unit_of(world, 1, "unit.corvette"),
        unit_of(world, 2, "unit.corvette"),
    );
    let body = nearest_body(world, me);
    let mut samples = Vec::new();
    for tick in 3..123_u64 {
        let angle = tick as f64 * 0.5;
        let f = ((angle.cos() * 1000.0) as i32, (angle.sin() * 1000.0) as i32);
        samples.push((
            tick,
            Steer {
                entity: me.0,
                face: 0,
                forward: f,
                right: (-f.1, f.0),
                keys: [tick % 3 == 0, tick % 7 == 0, false, false],
                aim: f,
                aim_entity: (tick % 2 == 0).then_some(foe.0),
                aim_ground: None,
                aim_body: Some(body),
                shots: (tick / 2) as u32,
                uses: (tick / 5) as u32,
                lands: 0,
                lifts: 0,
                pilot: false,
            },
        ));
    }
    let given = play_with(space_settings(), "unit.corvette", &samples, 130).given;
    assert!(given.len() > 10, "{}", given.len());
    for pair in given.windows(2) {
        assert!(pair[1].0 - pair[0].0 >= ORDER_GAP, "{pair:?}");
    }
    for start in 0..130 {
        let in_second = given
            .iter()
            .filter(|(t, _)| (start..start + 20).contains(t))
            .count() as u64;
        assert!(in_second <= ORDERS_PER_SECOND, "{in_second} at {start}");
    }
}

/// Task 211: the pilot's view is presentation only. The same keys with the pilot's view on
/// give the same orders and the same state as with the chase camera, and the HUD echoes it: its
/// panel says so and its camera line names the way back.
#[test]
fn the_pilots_view_changes_no_order_and_shows_on_the_panel() {
    const AIR: &str = "0 place 1 unit.jet_fighter @-25,-25\n0 place 2 unit.rifleman @0,40\n";
    let probe = settings_of(AIR).build().expect("probe").leader();
    let world = probe.world();
    let me = unit_of(world, 1, "unit.jet_fighter");
    let face = world.entity(me).unwrap().pos.face;
    let sample = |keys: [bool; 4], forward: (i32, i32), shots, pilot| Steer {
        entity: me.0,
        face,
        forward,
        right: (-forward.1, forward.0),
        keys,
        aim: forward,
        aim_entity: None,
        aim_ground: None,
        aim_body: None,
        shots,
        uses: 0,
        lands: 0,
        lifts: 0,
        pilot,
    };
    let (w, s, none) = (
        [true, false, false, false],
        [false, true, false, false],
        [false; 4],
    );
    let session = |pilot: &dyn Fn(u64) -> bool| -> Vec<(u64, Steer)> {
        let mut samples = vec![(5, sample(w, (1000, 0), 0, pilot(5)))];
        for tick in (10..90).step_by(5) {
            let a = tick as f64 / 90.0 * std::f64::consts::FRAC_PI_2;
            let f = ((a.cos() * 1000.0) as i32, (a.sin() * 1000.0) as i32);
            samples.push((tick, sample(none, f, (tick / 30) as u32, pilot(tick))));
        }
        samples.push((100, sample(s, (0, 1000), 2, pilot(100))));
        samples
    };
    let chase = play_on(AIR, "unit.jet_fighter", &session(&|_| false), 140);
    let pilot = play_on(AIR, "unit.jet_fighter", &session(&|_| true), 140);
    let switching = play_on(AIR, "unit.jet_fighter", &session(&|t| t % 20 < 10), 140);
    assert!(chase.given.len() >= 3, "{:?}", chase.given);
    for other in [&pilot, &switching] {
        assert_eq!(other.given, chase.given);
        assert_eq!(other.hash, chase.hash);
    }
    // The panel: the pilot's view as the render thread last said it.
    let mut control = DirectControl::default();
    control.enter(world, PLAYER, me).unwrap();
    let hud = control.hud(world, PLAYER).expect("the unit's panel");
    assert!(!hud.pilot);
    assert!(
        hud.hints
            .iter()
            .any(|h| h.contains("V or wheel in: pilot's view"))
    );
    control.steer(sample(none, (1000, 0), 0, true));
    let hud = control.hud(world, PLAYER).expect("the unit's panel");
    assert!(hud.pilot && hud.view == DriveView::Flight);
    assert!(
        hud.hints
            .iter()
            .any(|h| h.contains("V or wheel out: chase camera"))
    );
    assert!(
        hud.hints.len() <= 5,
        "the panel shows five lines: {:?}",
        hud.hints
    );
}

/// Task 230: the land key gives a `land` order and the take-off key a `lift`, only where they
/// make sense; both are the orders a click gives, so the journal replays them, and the HUD tells
/// the state (flying, landing, landed, taking off).
#[test]
fn the_land_and_take_off_keys_give_the_land_and_lift_orders() {
    use rom_render::FlightPhase;
    const AIR: &str = "0 place 1 unit.jet_fighter @-25,-25\n0 place 2 unit.rifleman @0,40\n";
    let mut core = settings_of(AIR).build().expect("leader").leader();
    let me = unit_of(core.world(), 1, "unit.jet_fighter");
    let face = core.world().entity(me).unwrap().pos.face;
    let mut control = DirectControl::default();
    control.enter(core.world(), PLAYER, me).expect("control");
    let mut steer = Steer {
        entity: me.0,
        face,
        forward: (1000, 0),
        right: (0, 1000),
        aim: (1000, 0),
        ..Steer::default()
    };
    let phase = |core: &MatchCore, control: &DirectControl| {
        control.hud(core.world(), PLAYER).expect("hud").flight
    };
    let press = |core: &mut MatchCore, control: &mut DirectControl, steer: Steer| {
        control.steer(steer);
        let given = control
            .turn(&mut OrderSink::Lead(core.world_mut()), PLAYER)
            .given;
        core.lead(Vec::new());
        given
    };
    let wait = |core: &mut MatchCore, ticks: u64| {
        for _ in 0..ticks {
            core.lead(Vec::new());
        }
    };
    // A jet placed in the air flies: T is refused; L lands it straight ahead (no ground in the
    // sights); once down L is refused and T takes it up again.
    assert_eq!(phase(&core, &control), Some(FlightPhase::Flying));
    steer.lifts = 1;
    assert!(press(&mut core, &mut control, steer.clone()).is_empty());
    wait(&mut core, ORDER_GAP);
    steer.lands = 1;
    let given = press(&mut core, &mut control, steer.clone());
    assert_eq!(given.len(), 1);
    assert_eq!(given[0].kind, "land");
    assert!(given[0].target_pos.is_some());
    assert_eq!(phase(&core, &control), Some(FlightPhase::Landing));
    wait(&mut core, 600);
    assert_eq!(phase(&core, &control), Some(FlightPhase::Landed));
    steer.lands = 2;
    assert!(press(&mut core, &mut control, steer.clone()).is_empty());
    wait(&mut core, ORDER_GAP);
    steer.lifts = 2;
    let given = press(&mut core, &mut control, steer.clone());
    assert_eq!(given.len(), 1);
    assert_eq!(given[0].kind, "lift");
    assert_eq!(phase(&core, &control), Some(FlightPhase::TakingOff));
    wait(&mut core, 600);
    assert_eq!(phase(&core, &control), Some(FlightPhase::Flying));
}
