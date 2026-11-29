// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Task 182: computer players act at a human pace for their difficulty. Every order a brain
//! submits is logged with its tick; the clicks (orders, with a group order to box-selected
//! units counted once) per minute, the longest burst and the delay between being able to pay
//! for a building or a technology and ordering it are measured per difficulty. Each scenario
//! runs twice to the same state.

mod common;

use rom_rules::{DefId, EntityClass, Owned, Rules};
use rom_sim::{Command, EntityId, PlayerId, Pos, World};
use std::collections::{BTreeMap, BTreeSet};

const ME: PlayerId = PlayerId(1);
/// Ticks in a game minute and in a game second.
const MINUTE: u64 = 1200;
const SECOND: u64 = 20;
/// The ten game minutes the budget test plays.
const TEN_MINUTES: u64 = 10 * MINUTE;

/// What the measured brain did over a match.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Pace {
    /// The tick of every order submitted, in order.
    ticks: Vec<u64>,
    /// The kind of every order submitted, in order.
    kinds: Vec<String>,
    /// The tick of every click: orders, a group order to box-selected units counted once.
    clicks: Vec<u64>,
    /// For every construction and research order: what it bought, its subject, the tick it
    /// was ordered and the ticks since it could last be paid for without a break.
    delays: Vec<(Kind, DefId, u64, u64)>,
    /// World hash at the end.
    hash: u64,
    /// The subjects of the construction and research orders.
    subjects: BTreeSet<DefId>,
}

/// What an order bought.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Building,
    City,
    Research,
    Age,
}

/// Most clicks within any `window` ticks.
fn busiest(ticks: &[u64], window: u64) -> usize {
    let mut most = 0;
    let mut first = 0;
    for (i, tick) in ticks.iter().enumerate() {
        while ticks[first] + window <= *tick {
            first += 1;
        }
        most = most.max(i + 1 - first);
    }
    most
}

impl Pace {
    /// Delays of some kinds of purchase, sorted.
    fn delays_of(&self, kinds: &[Kind]) -> Vec<u64> {
        let mut out: Vec<u64> = self
            .delays
            .iter()
            .filter(|(k, ..)| kinds.contains(k))
            .map(|(.., d)| *d)
            .collect();
        out.sort_unstable();
        out
    }
}

fn kind_of(rules: &Rules, command: &Command) -> Option<Kind> {
    let subject = command.subject?;
    match command.kind.as_str() {
        "construct" => Some(
            if rules
                .entity_types
                .get(&subject)
                .and_then(|t| t.territory.as_ref())
                .is_some_and(|t| t.is_city)
            {
                Kind::City
            } else {
                Kind::Building
            },
        ),
        "research" => Some(
            if rules
                .techs
                .get(&subject)
                .is_some_and(|t| t.kind == rom_rules::TechKind::Age)
            {
                Kind::Age
            } else {
                Kind::Research
            },
        ),
        _ => None,
    }
}

/// Whether the player could pay for `def` and has unlocked it.
fn payable(world: &World, def: DefId) -> bool {
    let rules = world.rules();
    let Some(player) = world.players().find(|p| p.id == ME) else {
        return false;
    };
    let active = player.active_sources();
    let owned: Owned = world
        .entities()
        .filter(|e| e.owner == ME && e.build_progress.is_none())
        .map(|e| e.type_id)
        .collect();
    rules.is_available(def, player.faction)
        && rules.is_unlocked(def, &active, &owned)
        && world
            .price(ME, def)
            .iter()
            .all(|(r, amount)| player.resources.get(r).copied().unwrap_or(0) >= *amount)
}

/// The group a command joins: a unit that moves and neither gathers nor builds, given the
/// same order as another in the same thought, is one click with it (a box-select).
type Group = (String, Option<DefId>, Option<EntityId>, Option<Pos>);

fn group_of(world: &World, command: &Command) -> Option<Group> {
    let e = world.entity(command.executor)?;
    let et = world.rules().entity_types.get(&e.type_id)?;
    (et.movement.is_some() && et.harvester.is_empty() && et.builder.is_none()).then(|| {
        (
            command.kind.clone(),
            command.subject,
            command.target_entity,
            command.target_pos,
        )
    })
}

/// Player one, played by the first of `sides`, on a generated map for `ticks`; the others
/// play too. `watch` names the subjects whose affordability is followed (a first run gives
/// them).
fn play(sides: &[(&str, &str)], seed: u64, ticks: u64, watch: &BTreeSet<DefId>) -> Pace {
    let rules = common::rules();
    let (mut world, mut brains) = common::start(&rules, seed, sides);
    let mut since: BTreeMap<DefId, u64> = BTreeMap::new();
    let mut pace = Pace {
        ticks: Vec::new(),
        kinds: Vec::new(),
        clicks: Vec::new(),
        delays: Vec::new(),
        hash: 0,
        subjects: BTreeSet::new(),
    };
    for _ in 0..ticks {
        let tick = world.tick();
        // Sampled every quarter second and just before every thought: a run of affordability
        // seen later than it began only shortens the delay measured.
        if tick % 5 == 0 || brains[0].thinks_at(tick) {
            for def in watch {
                if payable(&world, *def) {
                    since.entry(*def).or_insert(tick);
                } else {
                    since.remove(def);
                }
            }
        }
        let mut groups: Vec<Group> = Vec::new();
        let mut last: Option<EntityId> = None;
        let brain = &mut brains[0];
        for command in brain.think(&world, tick) {
            pace.ticks.push(tick);
            pace.kinds.push(command.kind.clone());
            // A further stretch of a line one builder lays is part of the same drag.
            let along =
                command.kind == "construct" && command.queue && last == Some(command.executor);
            last = Some(command.executor);
            match group_of(&world, &command) {
                _ if along => {}
                Some(group) if groups.contains(&group) => {}
                group => {
                    pace.clicks.push(tick);
                    groups.extend(group);
                }
            }
            if let Some(kind) = kind_of(&rules, &command) {
                let subject = command.subject.expect("a subject");
                pace.subjects.insert(subject);
                if let Some(from) = since.get(&subject) {
                    pace.delays.push((kind, subject, tick, tick - from));
                }
            }
            match world.submit(command.clone()) {
                Ok(_) => brain.accepted(),
                Err(error) => brain.rejected(&command, &error, tick),
            }
        }
        for other in brains.iter_mut().skip(1) {
            other.step(&mut world);
        }
        world.step();
    }
    pace.hash = world.hash();
    pace
}

/// Plays twice: once to learn what player one buys, once following those subjects. The two
/// runs must agree.
fn measure(sides: &[(&str, &str)], seed: u64, ticks: u64) -> Pace {
    let first = play(sides, seed, ticks, &BTreeSet::new());
    let second = play(sides, seed, ticks, &first.subjects);
    assert_eq!(
        first.ticks, second.ticks,
        "{sides:?}: the same orders twice"
    );
    assert_eq!(first.hash, second.hash, "{sides:?}: the same state twice");
    second
}

fn difficulty<'r>(rules: &'r Rules, key: &str) -> &'r rom_rules::AiDifficulty {
    &rules.ai_difficulties[key]
}

/// The budget's credit, replayed over the clicks: one click costs a minute of credit, the
/// credit grows by `orders_per_minute` a tick up to five seconds of it (at least one order),
/// and a brain starts with five seconds of it. Returns the lowest credit left after a click.
fn lowest_credit(clicks: &[u64], rate: i64) -> i64 {
    let minute = MINUTE as i64;
    let cap = (rate * 100).max(minute);
    let mut credit = rate * 100;
    let mut at = 0;
    let mut lowest = credit;
    for tick in clicks {
        credit = (credit + rate * (*tick - at) as i64).min(cap);
        at = *tick;
        credit -= minute;
        lowest = lowest.min(credit);
    }
    lowest
}

/// Easiest, against a moderate player, never gives more orders over ten game minutes than its
/// budget allows, never two within three seconds, and starts with no burst of orders.
#[test]
fn easiest_keeps_within_its_budget() {
    let rules = common::rules();
    let easiest = difficulty(&rules, "easiest");
    let pace = measure(
        &[("balanced", "easiest"), ("balanced", "moderate")],
        3,
        TEN_MINUTES,
    );
    assert!(
        pace.clicks.len() >= 20,
        "it plays: {} clicks",
        pace.clicks.len()
    );
    assert!(
        lowest_credit(&pace.clicks, easiest.orders_per_minute) >= 0,
        "within the budget"
    );
    let per_minute = pace.clicks.len() as i64 * MINUTE as i64 / TEN_MINUTES as i64;
    assert!(
        per_minute <= easiest.orders_per_minute,
        "{per_minute} clicks a minute"
    );
    assert!(
        pace.clicks.windows(2).all(|w| w[1] - w[0] >= 3 * SECOND),
        "never two clicks within three seconds"
    );
    assert!(
        pace.clicks[0] >= easiest.reaction_ticks as u64 - easiest.think_interval_ticks as u64,
        "the first order after the reaction time: {}",
        pace.clicks[0]
    );
}

/// Nothing is built or researched sooner than half the difficulty's decision time after it
/// could be paid for, at the slowest, a middle and the fastest difficulty.
#[test]
fn nothing_is_bought_before_it_is_decided() {
    let rules = common::rules();
    for key in ["easiest", "moderate", "toughest"] {
        let d = difficulty(&rules, key);
        let pace = measure(&[("balanced", key)], 7, 6 * MINUTE);
        let delays = pace.delays_of(&[Kind::Building, Kind::City, Kind::Research, Kind::Age]);
        assert!(delays.len() >= 5, "{key}: {} purchases", delays.len());
        let soonest = pace.delays.iter().min_by_key(|(.., d)| *d).unwrap();
        assert!(
            soonest.3 * 2 >= d.decision_ticks as u64,
            "{key}: {soonest:?} sooner than half of {} ticks",
            d.decision_ticks
        );
    }
}

/// An armed unit type of the first age that fights for a living (as the military tests pick
/// their soldier).
fn soldier(rules: &Rules) -> DefId {
    rules
        .entity_types
        .values()
        .find(|t| {
            t.class == EntityClass::Unit
                && !t.weapons.is_empty()
                && t.harvester.is_empty()
                && t.builder.is_none()
                && t.container.is_none()
                && t.movement.is_some()
                && t.upgrades_from_id.is_none()
        })
        .unwrap()
        .id
}

/// Ticks from enemy soldiers appearing inside a city of player one, played at `key`, to its
/// first order against them, with the soldiers appearing `offset` ticks into a thought.
/// Returns the ticks and the state.
fn reaction(key: &str, offset: u64) -> (u64, u64) {
    let rules = common::rules();
    let (mut world, mut brains) =
        common::plain(&rules, 5, &[("balanced", key), ("balanced", "moderate")]);
    let unit = soldier(&rules);
    let city = world
        .entities()
        .find(|e| e.owner == ME && world.rules().entity_types[&e.type_id].territory.is_some())
        .unwrap()
        .pos;
    // A home guard first.
    for i in 0..4 {
        let at = world.offset(city, -3000 + 2000 * i, 6000);
        world.spawn(unit, ME, at).unwrap();
    }
    let mut only_me = brains.remove(0);
    common::run(&mut world, std::slice::from_mut(&mut only_me), 600);
    while !only_me.thinks_at(world.tick()) {
        common::run(&mut world, std::slice::from_mut(&mut only_me), 1);
    }
    common::run(&mut world, std::slice::from_mut(&mut only_me), offset);
    let at = world.offset(city, 4000, -4000);
    let intruders: Vec<EntityId> = (0..3)
        .map(|i| {
            let pos = world.offset(at, 800 * i, 0);
            world.spawn(unit, PlayerId(2), pos).unwrap()
        })
        .collect();
    let appeared = world.tick();
    while world.tick() < appeared + 2000 {
        let tick = world.tick();
        let orders = only_me.think(&world, tick);
        let answer = orders.iter().any(|o| {
            o.target_entity.is_some_and(|t| intruders.contains(&t))
                || o.target_pos
                    .is_some_and(|p| world.distance(p, at).is_some_and(|d| d <= 4000))
        });
        for order in orders {
            match world.submit(order.clone()) {
                Ok(_) => only_me.accepted(),
                Err(error) => only_me.rejected(&order, &error, tick),
            }
        }
        if answer {
            return (tick - appeared, world.hash());
        }
        world.step();
    }
    panic!("{key}: no answer to the intruders");
}

/// Toughest answers intruders within five ticks, wherever in its thinking they appear; the
/// slowest level takes its eight to ten seconds. Run twice, the same.
#[test]
fn toughest_answers_within_five_ticks() {
    let rules = common::rules();
    let toughest = difficulty(&rules, "toughest");
    for offset in 0..toughest.think_interval_ticks.max(1) as u64 {
        let (ticks, _) = reaction("toughest", offset);
        assert!(ticks <= 5, "toughest answered after {ticks} ticks");
    }
    let (slow, hash) = reaction("easiest", 0);
    assert!(
        (8 * SECOND..=10 * SECOND).contains(&slow),
        "easiest answered after {slow} ticks"
    );
    assert_eq!(reaction("easiest", 0), (slow, hash), "run twice, the same");
}

fn median(values: &[u64]) -> Option<u64> {
    (!values.is_empty()).then(|| values[values.len() / 2])
}

fn seconds(ticks: Option<u64>) -> String {
    ticks.map_or("-".into(), |t| format!("{:.1}", t as f64 / SECOND as f64))
}

/// The measurement table of the task card, one computer player alone on seed 7: run with
/// `PACE_MINUTES=40 cargo test -p rom-ai --release --test human_pace -- --ignored --nocapture`.
#[test]
#[ignore]
fn pace_table() {
    let rules = common::rules();
    let mut keys: Vec<(i64, String)> = rules
        .ai_difficulties
        .values()
        .map(|d| (d.rank, d.key.clone()))
        .collect();
    keys.sort();
    let minutes: u64 = std::env::var("PACE_MINUTES")
        .ok()
        .and_then(|m| m.parse().ok())
        .unwrap_or(10);
    println!(
        "| difficulty | clicks/min | orders/min | most clicks in 1 s | in 10 s | first click (s) | clicks in first 10 s | build delay min/median (s) | research delay min/median (s) | purchases |"
    );
    for (_, key) in keys {
        let pace = measure(&[("balanced", key.as_str())], 7, minutes * MINUTE);
        let builds = pace.delays_of(&[Kind::Building, Kind::City]);
        let research = pace.delays_of(&[Kind::Research, Kind::Age]);
        let early = pace.clicks.iter().filter(|t| **t < 10 * SECOND).count();
        println!(
            "| {key} | {:.1} | {:.1} | {} | {} | {} | {} | {} / {} | {} / {} | {} |",
            pace.clicks.len() as f64 / minutes as f64,
            pace.ticks.len() as f64 / minutes as f64,
            busiest(&pace.clicks, SECOND),
            busiest(&pace.clicks, 10 * SECOND),
            seconds(pace.clicks.first().copied()),
            early,
            seconds(builds.first().copied()),
            seconds(median(&builds)),
            seconds(research.first().copied()),
            seconds(median(&research)),
            builds.len() + research.len(),
        );
        let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
        for kind in &pace.kinds {
            *kinds.entry(kind).or_default() += 1;
        }
        println!("  orders by kind: {kinds:?}");
    }
}
