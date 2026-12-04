// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Tests of direct control (task 200).

use super::*;
use crate::selection::PLAYER;
use rom_match::{Entry, Journal, MatchCore, ScriptSetup};

/// A small planet: player one's rifleman stands south of its city, player two's six tiles
/// farther south; no computer players.
const SCENE: &str = "0 place 1 unit.rifleman @0,6\n0 place 2 unit.rifleman @0,12\n";

fn settings() -> rom_match::MatchSettings {
    let options = crate::args::Options {
        sphere: Some(64),
        single_planet: true,
        players: 2,
        no_ai: true,
        ..crate::args::Options::default()
    };
    options.match_settings(ScriptSetup::scan(SCENE).expect("scene"))
}

fn rifleman_of(world: &World, owner: u32) -> EntityId {
    let rules = world.rules();
    world
        .entities()
        .find(|e| e.owner == PlayerId(owner) && rules.def(e.type_id).key == "unit.rifleman")
        .expect("the scene's rifleman")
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
        shots,
        uses: 0,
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
/// unit went each tick (milli-tiles) and the final hash.
struct Played {
    given: Vec<(u64, Command)>,
    journals: Vec<Journal>,
    steps: Vec<u64>,
    hash: u64,
}

/// Plays `samples` on a leader for `ticks` ticks.
fn play(samples: &[(u64, Steer)], ticks: u64) -> Played {
    let mut core: MatchCore = settings().build().expect("leader").leader();
    let me = rifleman_of(core.world(), 1);
    let mut control = DirectControl::default();
    control.enter(core.world(), PLAYER, me).expect("control");
    let (mut given, mut journals, mut steps) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..ticks {
        let tick = core.world().tick();
        for (_, steer) in samples.iter().filter(|(at, _)| *at == tick) {
            control.steer(steer.clone());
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
    }
    Played {
        given,
        journals,
        steps,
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
                shots: (tick / 2) as u32,
                uses: 0,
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
