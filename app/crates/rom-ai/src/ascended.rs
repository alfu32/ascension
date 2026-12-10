// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! An ascended computer player's play (task 236, `docs/ascended-play.md` section 5): it keeps
//! its avatar near its spawn on Empyrean and fights the avatars that come close; it uses its
//! powers as their cooldowns allow, on the targets nearest its win; as the good it places
//! stellarators where players live. Its descent waits while it has a power to use.
//!
//! Every action is an order. Targets are ranked in integers and id order; a careless mind (the
//! difficulty's `mistake_pct`) now and then takes the runner-up.

use crate::view::far;
use rom_rules::BodyKind;
use rom_sim::{
    BodyId, CREATE_BODY, CREATE_STAR, Command, DESTROY_CITY, DESTROY_PLANET, DESTROY_STAR,
    EntityId, EvilProgress, GoodProgress, PLACE_STELLARATOR, PlayerId, PlayerStatus, Pos, Side,
    World,
};
use std::{cmp::Reverse, collections::BTreeMap};

/// An enemy avatar this near the avatar's post is fought, milli-tiles.
const ENGAGE: u64 = 16_000;
/// An idle avatar farther than this from its post walks back to it, milli-tiles.
const LEASH: u64 = 6_000;
/// An avatar busy farther than this from its post (chasing) is called back, milli-tiles.
const CHASE: u64 = 24_000;
/// Stellarators a body is given at most: one near its cities, one far across it.
const RINGS_PER_BODY: usize = 2;
/// A second stellarator on a body stands at least this far from the first, milli-tiles.
const RINGS_APART: u64 = 48_000;
/// Places weighed for a stellarator in one thought.
const RING_PROBES: usize = 64;
/// How far beyond a city's economic radius a stellarator is looked for, milli-tiles.
const RING_OFFSET: i64 = 6_000;
/// Directions a stellarator is looked for around a city, × 1000.
const AROUND: [(i64, i64); 8] = [
    (1000, 0),
    (707, 707),
    (0, 1000),
    (-707, 707),
    (-1000, 0),
    (-707, -707),
    (0, -1000),
    (707, -707),
];

/// What an ascended player decided in one thought: its orders, most urgent first, and whether
/// a power of its path still has something to do (then it does not descend).
pub(crate) struct Decision {
    pub orders: Vec<Command>,
    pub has_power: bool,
}

/// One thought of an ascended player whose path is chosen. `post` is where its avatar keeps
/// watch (set to where the avatar stands when first seen); `slip` a careless moment.
pub(crate) fn think(world: &World, me: PlayerId, post: &mut Option<Pos>, slip: bool) -> Decision {
    let mut orders = Vec::new();
    let avatar = world.avatar(me).and_then(|id| world.entity(id));
    // The post is on Empyrean, where the avatar first stood; anything else is forgotten.
    match avatar {
        Some(a) if post.is_none_or(|p| p.body != a.pos.body) => {
            *post = Some(a.pos);
        }
        None => *post = None,
        _ => {}
    }
    let mut back = None;
    if let (Some(a), Some(at)) = (avatar, *post) {
        match guard(world, me, a.id, at) {
            Some(Guard::Fight(order)) => orders.push(order),
            Some(Guard::Return(order)) => back = Some(order),
            None => {}
        }
    }
    let has_power = match world.side(me) {
        Some(Side::Good) => good(world, me, slip, &mut orders),
        Some(Side::Evil) => evil(world, me, slip, &mut orders),
        None => false,
    };
    orders.extend(back);
    Decision { orders, has_power }
}

/// A plain order of `me` without an executor.
fn power(me: PlayerId, kind: &str, entity: Option<EntityId>, at: Option<Pos>) -> Command {
    Command {
        player: me,
        executor: EntityId(0),
        kind: kind.into(),
        subject: None,
        target_entity: entity,
        target_pos: at,
        queue: false,
        text: None,
        facing: None,
    }
}

/// The best of `ranked` (greatest key first), or the runner-up on a careless moment.
fn pick<K: Ord, T>(mut ranked: Vec<(K, T)>, slip: bool) -> Option<T> {
    ranked.sort_by(|a, b| b.0.cmp(&a.0));
    let index = usize::from(slip && ranked.len() > 1);
    ranked.into_iter().nth(index).map(|(_, t)| t)
}

/// The players `me` works against: material players it is not allied with.
fn rivals(world: &World, me: PlayerId) -> Vec<PlayerId> {
    world
        .players()
        .map(|p| p.id)
        .filter(|p| {
            *p != PlayerId(0)
                && *p != me
                && !world.allied(me, *p)
                && matches!(
                    world.player_status(*p),
                    Some(PlayerStatus::Playing | PlayerStatus::Won)
                )
        })
        .collect()
}

/// What the avatar is told: to fight, or to walk back to its post.
enum Guard {
    Fight(Command),
    Return(Command),
}

/// Keeps the avatar at its post: an enemy avatar it sees near the post is attacked; an idle
/// avatar strayed from it, or one that chased too far, walks back.
fn guard(world: &World, me: PlayerId, avatar: EntityId, post: Pos) -> Option<Guard> {
    let a = world.entity(avatar)?;
    let seen = |p: Pos| {
        world.is_visible_on_body(
            me,
            p.body,
            p.face,
            p.x.div_euclid(1000),
            p.y.div_euclid(1000),
        )
    };
    let foe = world
        .avatars()
        .filter(|(p, _)| *p != me && !world.allied(me, *p))
        .filter_map(|(_, id)| world.entity(id))
        .filter(|e| e.pos.body == post.body && e.hp > 0 && seen(e.pos))
        .map(|e| (far(world, post, e.pos), e.id))
        .filter(|(d, _)| *d <= ENGAGE)
        .min();
    let order = |kind: &str, entity: Option<EntityId>, at: Option<Pos>| Command {
        executor: avatar,
        ..power(me, kind, entity, at)
    };
    let front = a.orders().front();
    if let Some((_, foe)) = foe {
        if front.is_some_and(|o| o.kind == "attack" && o.target_entity == Some(foe)) {
            return None;
        }
        return Some(Guard::Fight(order("attack", Some(foe), None)));
    }
    let away = far(world, a.pos, post);
    let going_back = front.is_some_and(|o| o.kind == "move" && o.target_pos == Some(post));
    if !going_back && ((front.is_none() && away > LEASH) || away > CHASE) {
        return Some(Guard::Return(order("move", None, Some(post))));
    }
    None
}

/// The point of the star map of a system.
fn map_point(world: &World, system: u32) -> Option<[i64; 3]> {
    world
        .systems()
        .iter()
        .find(|s| s.id == system)
        .map(|s| [s.x, s.y, s.z].map(i64::from))
}

/// The star-map points of the systems where rivals have cities.
fn rival_systems(world: &World, me: PlayerId) -> Vec<[i64; 3]> {
    let mut points: Vec<[i64; 3]> = rivals(world, me)
        .into_iter()
        .flat_map(|p| world.cities(p))
        .filter_map(|id| world.entity(id))
        .filter_map(|e| world.body(e.pos.body).map(|b| b.system))
        .filter_map(|s| map_point(world, s))
        .collect();
    points.sort_unstable();
    points.dedup();
    points
}

/// Squared star-map distance from `p` to the nearest of `points`; the most when there is none.
fn farness(p: [i64; 3], points: &[[i64; 3]]) -> i64 {
    points
        .iter()
        .map(|q| rom_geo::starmap::dist2(p, *q))
        .min()
        .unwrap_or(i64::MAX)
}

/// Whether a system holds the black hole or Empyrean: nothing is created or destroyed there.
fn celestial(world: &World, system: u32) -> bool {
    world
        .bodies()
        .iter()
        .any(|b| b.system == system && matches!(b.kind, BodyKind::BlackHole | BodyKind::Celestial))
}

// ----- the good -------------------------------------------------------------------------------

/// The good's powers: create a star when it can, else a planet body, and bring to life the
/// bodies that count; place a stellarator when its wait is over. Returns whether a power that
/// leads to the win still has something to do.
fn good(world: &World, me: PlayerId, slip: bool, orders: &mut Vec<Command>) -> bool {
    let Some(g) = world.good_progress(me) else {
        return false;
    };
    let tick = world.tick();
    let mut has = false;
    // Stars first: they win.
    if g.stars_open() && g.stars < g.stars_needed {
        if tick < g.star_ready {
            has = true;
        } else if let Some(point) = star_site(world, me, slip) {
            has = true;
            orders.push(Command {
                text: Some(rom_sim::map_point_text(point)),
                ..power(me, CREATE_STAR, None, None)
            });
        }
    }
    // Then planet bodies, while the created ones brought to life are short of the stars.
    let own_dormant = world
        .created_bodies()
        .filter(|(b, c)| c.by == me && world.dormant(*b).is_some())
        .count() as u32;
    if g.bodies_open() && g.created_living + own_dormant < g.create_needed {
        if tick < g.body_ready {
            has = true;
        } else if let Some(at) = body_site(world, me) {
            has = true;
            orders.push(power(me, CREATE_BODY, None, Some(at)));
        }
    }
    // Bodies brought to life: its own creations first, then the largest.
    if let Some(marker) = life_target(world, me, &g, slip) {
        has = true;
        orders.push(power(me, "bring_life", Some(marker), None));
    }
    if tick >= g.stellarator_ready
        && let Some(at) = ring_site(world, me)
    {
        orders.push(power(me, PLACE_STELLARATOR, None, Some(at)));
    }
    has
}

/// The marker of the body to bring to life: a dormant body that counts on the path, its own
/// creations first while they are short of the stars, then the largest surface, a body no ally
/// draws an income from before one it does, the lower id on a tie.
fn life_target(world: &World, me: PlayerId, g: &GoodProgress, slip: bool) -> Option<EntityId> {
    let mine = |body: BodyId| world.created_bodies().any(|(b, c)| b == body && c.by == me);
    let allied_claim = |body: BodyId| {
        world
            .claims()
            .any(|(b, p)| b == body && p != me && world.allied(me, p))
    };
    let terraforming = g.terraformed < g.terraform_needed;
    let creating = g.created_living < g.create_needed;
    let ranked: Vec<_> = world
        .dormant_bodies()
        .filter(|(body, _)| world.life_check(me, *body).is_ok())
        .filter(|(body, _)| terraforming || (creating && mine(*body)))
        .filter_map(|(body, dormant)| {
            let marker = world.body_marker(body)?;
            let key = (
                creating && mine(body),
                !allied_claim(body),
                dormant.n,
                Reverse(body),
            );
            Some((key, marker))
        })
        .collect();
    pick(ranked, slip)
}

/// A free orbit for a planet body: in the system farthest from the rivals' cities (the lower id
/// on a tie), the innermost orbit the simulation accepts.
fn body_site(world: &World, me: PlayerId) -> Option<Pos> {
    let enemies = rival_systems(world, me);
    let clearance = world
        .rules()
        .constant("ascended.orbit_clearance")
        .unwrap_or(3000)
        .max(1);
    let mut systems: Vec<(Reverse<i64>, u32)> = world
        .systems()
        .iter()
        .filter(|s| !celestial(world, s.id))
        .filter_map(|s| Some((Reverse(farness(map_point(world, s.id)?, &enemies)), s.id)))
        .collect();
    systems.sort_unstable();
    for (_, system) in systems {
        let (Some(space), reach, scale) = (
            world.space_of(system),
            world.system_reach(system),
            world.system_scale(system).max(1),
        ) else {
            continue;
        };
        let Some(centre) = world.body_position(space) else {
            continue;
        };
        // Half the clearance apart, from the clearance out to the system's reach, in tiles of
        // its plane.
        let step = (clearance / 2).max(500);
        let outer = reach * 1000 / scale;
        let mut r = clearance + step / 2;
        while r <= outer {
            let at = Pos {
                x: (i64::from(centre.x) + r) as i32,
                ..centre
            };
            if world.create_body_check(me, at).is_ok() {
                return Some(at);
            }
            r += step;
        }
    }
    None
}

/// A point for a star: beside a system (one or two spacings out, along the 26 directions of a
/// cube), the farthest from the rivals' systems, then the nearest the other systems (the
/// galaxy stays together), that the simulation accepts.
fn star_site(world: &World, me: PlayerId, slip: bool) -> Option<[i64; 3]> {
    let enemies = rival_systems(world, me);
    let spacing = world
        .rules()
        .constant("ascended.star_spacing")
        .unwrap_or(60)
        .max(1);
    let all: Vec<[i64; 3]> = world
        .systems()
        .iter()
        .map(|s| [s.x, s.y, s.z].map(i64::from))
        .collect();
    let mut ranked = Vec::new();
    for s in world.systems().iter().filter(|s| !celestial(world, s.id)) {
        let from = [s.x, s.y, s.z].map(i64::from);
        for d in directions() {
            for k in [1, 2] {
                let p = [0, 1, 2].map(|i| from[i] + d[i] * spacing * k);
                if world.create_star_check(me, p).is_ok() {
                    let key = (farness(p, &enemies), Reverse(farness(p, &all)), Reverse(p));
                    ranked.push((key, p));
                }
            }
        }
    }
    ranked.sort_unstable();
    ranked.dedup();
    pick(ranked, slip)
}

/// The 26 directions to the neighbours of a cube cell.
fn directions() -> impl Iterator<Item = [i64; 3]> {
    (-1..=1)
        .flat_map(|x| (-1..=1).flat_map(move |y| (-1..=1).map(move |z| [x, y, z])))
        .filter(|d| *d != [0, 0, 0])
}

/// Where to place a stellarator: on a planet where players live, an ally's first, then the one
/// with the most cities (the lower id on a tie); a planet holds two at most, the first near its
/// cities (an ally's first), the second the farthest from the first it may stand beside a
/// city, if far enough. None stands where nobody lives: a system's stellarators all answer its
/// address, and one on an empty body would take travellers away from the planet they were
/// sent to.
fn ring_site(world: &World, me: PlayerId) -> Option<Pos> {
    let empyrean = world.empyrean();
    let mut rings: BTreeMap<BodyId, Vec<Pos>> = BTreeMap::new();
    for (id, _) in world.stellarators() {
        if let Some(e) = world.entity(id) {
            rings.entry(e.pos.body).or_default().push(e.pos);
        }
    }
    let mut cities: BTreeMap<BodyId, Vec<(bool, EntityId, Pos)>> = BTreeMap::new();
    for p in world.players().map(|p| p.id).filter(|p| *p != PlayerId(0)) {
        let ally = p != me && world.allied(me, p);
        for id in world.cities(p) {
            if let Some(e) = world.entity(id) {
                cities
                    .entry(e.pos.body)
                    .or_default()
                    .push((ally, id, e.pos));
            }
        }
    }
    let mut bodies: Vec<_> = world
        .surfaces()
        .iter()
        .map(|s| s.body())
        .filter(|b| Some(*b) != empyrean)
        .filter(|b| rings.get(b).map_or(0, Vec::len) < RINGS_PER_BODY)
        .filter_map(|b| {
            let here = cities.get(&b)?;
            let allies = here.iter().filter(|c| c.0).count();
            Some((Reverse((allies, here.len())), b))
        })
        .collect();
    bodies.sort_unstable();
    for (_, body) in bodies {
        let here = cities.get(&body).map_or(&[][..], Vec::as_slice);
        let mut near: Vec<(Reverse<bool>, EntityId, Pos)> = here
            .iter()
            .map(|(a, id, p)| (Reverse(*a), *id, *p))
            .collect();
        near.sort_unstable_by_key(|(ally, id, _)| (*ally, *id));
        let places = near.iter().flat_map(|(_, id, at)| {
            let reach = world.city_economic_radius(*id).max(0) + RING_OFFSET;
            AROUND.map(|(dx, dy)| world.offset(*at, dx * reach / 1000, dy * reach / 1000))
        });
        let standing = rings.get(&body).map_or(&[][..], Vec::as_slice);
        let mut sites = places
            .take(RING_PROBES)
            .filter_map(|at| world.stellarator_site(me, at, 0).ok());
        let site = if standing.is_empty() {
            sites.next()
        } else {
            sites
                .map(|s| {
                    let apart = standing
                        .iter()
                        .map(|r| far(world, *r, s))
                        .min()
                        .unwrap_or(0);
                    (apart, s)
                })
                .filter(|(apart, _)| *apart >= RINGS_APART)
                .max_by_key(|(apart, s)| (*apart, Reverse((s.face, s.x, s.y))))
                .map(|(_, s)| s)
        };
        if site.is_some() {
            return site;
        }
    }
    None
}

// ----- the evil -------------------------------------------------------------------------------

/// Targets with the key they are ranked by, greatest best.
type Ranked<K, T> = Vec<(K, T)>;

/// What each player has on each body (and in each system's plane), by entity count.
type Presence = BTreeMap<BodyId, BTreeMap<PlayerId, i64>>;

/// The evil's powers: the highest one ready with a target (a star system, else a planet, else a
/// city), of the strongest rival first. Returns whether a power still has something to do.
fn evil(world: &World, me: PlayerId, slip: bool, orders: &mut Vec<Command>) -> bool {
    let Some(e) = world.evil_progress(me) else {
        return false;
    };
    let rivals = rivals(world, me);
    let mut strength: BTreeMap<PlayerId, i64> = BTreeMap::new();
    let mut presence: Presence = BTreeMap::new();
    for x in world.entities().filter(|x| rivals.contains(&x.owner)) {
        *strength.entry(x.owner).or_default() += 1;
        *presence
            .entry(x.pos.body)
            .or_default()
            .entry(x.owner)
            .or_default() += 1;
    }
    for (body, holder) in world.claims() {
        if rivals.contains(&holder) {
            *presence.entry(body).or_default().entry(holder).or_default() += 1;
        }
    }
    // A power cooling down counts while a target is left for it (its targets are then not
    // checked); a ready one counts when the simulation accepts one of them.
    let ready = |at: u64| world.tick() >= at;
    let mut has = false;
    let mut chosen = None;
    if e.systems_open() {
        let targets = system_targets(world, me, &strength, &presence, &e);
        has |= !targets.is_empty();
        if ready(e.system_ready) {
            chosen = pick(targets, slip).map(|at| power(me, DESTROY_STAR, None, Some(at)));
        }
    }
    if e.planets_open() {
        let targets = planet_targets(world, me, &strength, &presence, &e);
        has |= !targets.is_empty();
        if chosen.is_none() && ready(e.planet_ready) {
            chosen = pick(targets, slip).map(|m| power(me, DESTROY_PLANET, Some(m), None));
        }
    }
    let targets = city_targets(world, me, &strength, &rivals, &e);
    has |= !targets.is_empty();
    if chosen.is_none() && ready(e.city_ready) {
        chosen = pick(targets, slip).map(|c| power(me, DESTROY_CITY, Some(c), None));
    }
    orders.extend(chosen);
    has
}

/// The rivals' cities, the strongest rival's first, its capital first, the lower id on a tie;
/// while the power is ready, only those the simulation accepts.
fn city_targets(
    world: &World,
    me: PlayerId,
    strength: &BTreeMap<PlayerId, i64>,
    rivals: &[PlayerId],
    e: &EvilProgress,
) -> Ranked<(i64, bool, Reverse<EntityId>), EntityId> {
    let ready = world.tick() >= e.city_ready;
    rivals
        .iter()
        .flat_map(|p| {
            let capital = world.capital(*p);
            world.cities(*p).into_iter().map(move |c| {
                let key = (
                    strength.get(p).copied().unwrap_or(0),
                    capital == Some(c),
                    Reverse(c),
                );
                (key, c)
            })
        })
        .filter(|(_, c)| !ready || world.destroy_city_check(me, *c).is_ok())
        .collect()
}

/// What rivals hold on `bodies`: the strength of the strongest rival there, then how much the
/// rivals hold there.
fn weigh(strength: &BTreeMap<PlayerId, i64>, presence: &Presence, bodies: &[BodyId]) -> (i64, i64) {
    let mut top = 0;
    let mut count = 0;
    for owners in bodies.iter().filter_map(|b| presence.get(b)) {
        for (owner, n) in owners {
            top = top.max(strength.get(owner).copied().unwrap_or(0));
            count += n;
        }
    }
    (top, count)
}

/// Planets and resource bodies, those of the strongest rival first, then those where the rivals
/// hold most, the lower id on a tie; while the power is ready, only those the simulation
/// accepts.
fn planet_targets(
    world: &World,
    me: PlayerId,
    strength: &BTreeMap<PlayerId, i64>,
    presence: &Presence,
    e: &EvilProgress,
) -> Ranked<((i64, i64), Reverse<BodyId>), EntityId> {
    let ready = world.tick() >= e.planet_ready;
    world
        .bodies()
        .iter()
        .filter(|b| matches!(b.kind, BodyKind::Habitable | BodyKind::Resource))
        .filter_map(|b| {
            let marker = world.body_marker(b.id)?;
            if ready && world.destroy_planet_check(me, marker).is_err() {
                return None;
            }
            Some(((weigh(strength, presence, &[b.id]), Reverse(b.id)), marker))
        })
        .collect()
}

/// Star systems, those of the strongest rival first, then those where the rivals hold most,
/// the lower id on a tie; the target is the system's star in its plane. While the power is
/// ready, only those the simulation accepts.
fn system_targets(
    world: &World,
    me: PlayerId,
    strength: &BTreeMap<PlayerId, i64>,
    presence: &Presence,
    e: &EvilProgress,
) -> Ranked<((i64, i64), Reverse<u32>), Pos> {
    let ready = world.tick() >= e.system_ready;
    world
        .systems()
        .iter()
        .filter(|s| !celestial(world, s.id))
        .filter_map(|s| {
            let space = world.space_of(s.id)?;
            let at = world.body_position(space)?;
            if ready && world.destroy_star_check(me, at).is_err() {
                return None;
            }
            let bodies: Vec<BodyId> = world
                .bodies()
                .iter()
                .filter(|b| b.system == s.id)
                .map(|b| b.id)
                .collect();
            Some(((weigh(strength, presence, &bodies), Reverse(s.id)), at))
        })
        .collect()
}
