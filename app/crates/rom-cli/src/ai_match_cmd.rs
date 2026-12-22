// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The `rom ai-match` subcommand: a headless match in which every player is a computer.

use std::{collections::BTreeMap, path::PathBuf, sync::Arc, time::Instant};

use rom_ai::Brain;
use rom_mapgen::{
    MapRequest, StartPlacement, Universe, UniverseRequest, generate_fair, generate_universe_placed,
};
use rom_rules::{DefId, ResourceKind, Rules};
use rom_sim::{BodyId, CityArea, EconomyPace, MatchOptions, Player, PlayerId, Pos, World};

const USAGE: &str = "usage: rom ai-match --db <rules.db> --seed <n> --players <profile[:difficulty],...> --ticks <n> [--universe] [--trace <ticks>] [--city-area <on|off>] [--gather-rate <100|50|25|10|5|2|1>] [--research-speed <1000|500|200|100|50|25|20|10|5|1>] [--style <map style key>] [--start-age <age key>] [--start-placement <separate|together>] [--city-spacing <milli-tiles> [--city-spacing-strict]]";
/// Builders each player starts with, as in the application.
const BUILDERS: usize = 5;
/// Amount of every base resource each player starts with, as in the application.
const START_RESOURCES: i64 = 500;
/// Amount of every base resource each player starts with in a later age (`--start-age`), as the
/// rich-start scripts give.
const RICH_START_RESOURCES: i64 = 100_000;
/// Difficulty of a player given without one.
const DEFAULT_DIFFICULTY: &str = "moderate";
/// Ticks between samples of the income rates for the gathered totals.
const SAMPLE_TICKS: u64 = 20;

/// What the command was asked to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// Match seed: map, simulation and brains.
    pub seed: u64,
    /// Profile and difficulty key of each player, in player order.
    pub players: Vec<(String, String)>,
    /// Ticks to run.
    pub ticks: u64,
    /// Each race on its own home planet in a generated universe, instead of one shared map.
    pub universe: bool,
    /// Print every player's economy each this many ticks; 0 prints nothing.
    pub trace: u64,
    /// Side of the flat map in tiles; 0 picks it from the number of players.
    pub side: u32,
    /// Seed of the map or universe when it differs from the match seed.
    pub map_seed: Option<u64>,
    /// Map style key of the universe; `None` picks the one with the most neutral systems.
    pub universe_style: Option<String>,
    /// Where the players start in the universe; `None` takes the rules' default.
    pub start_placement: Option<StartPlacement>,
    /// Whether the city area limits building (task 158); it overrides the options' own.
    pub city_area: CityArea,
    /// The economy's pace (task 159); it overrides the options' own.
    pub pace: EconomyPace,
    /// Task 163: every player starts in this age (key) with everything researchable up to it
    /// researched and a rich stock, as the rich-start scripts give player one; `None` starts in
    /// the first age.
    pub start_age: Option<String>,
    /// Task 241: every brain founds its cities at least this far apart (milli-tiles,
    /// `Brain::set_city_spacing`); `None` keeps to the rules' spacing.
    pub city_spacing: Option<i64>,
    /// Task 241: the brains never found nearer than `city_spacing`
    /// (`Brain::set_city_spacing_strict`).
    pub city_spacing_strict: bool,
}

/// One player's line of the result table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerResult {
    /// The player.
    pub player: PlayerId,
    /// Profile key.
    pub profile: String,
    /// Difficulty key.
    pub difficulty: String,
    /// Faction key.
    pub faction: String,
    /// Key of the age reached.
    pub age: String,
    /// Ordinal of the age reached.
    pub age_ordinal: i64,
    /// Tick at which each later age was reached.
    pub age_ticks: Vec<u64>,
    /// Cities.
    pub cities: usize,
    /// Buildings.
    pub buildings: usize,
    /// Units.
    pub units: usize,
    /// Workers.
    pub workers: usize,
    /// Military units.
    pub military: usize,
    /// Technologies researched.
    pub techs: usize,
    /// Resources gathered: the income paid over the match, all base resources together.
    pub gathered: i64,
    /// Orders issued.
    pub orders: u64,
    /// Orders the simulation rejected.
    pub rejected: u64,
    /// Longest run of rejections in a row.
    pub max_reject_streak: u64,
    /// Rejections by the simulation's reason.
    pub rejections: BTreeMap<String, u64>,
    /// Thoughts.
    pub thinks: u64,
    /// Processor time spent thinking, in microseconds (not deterministic).
    pub think_us: u128,
    /// Longest single thought, in microseconds of processor time (not deterministic).
    pub max_think_us: u128,
    /// Task 163, in a universe: the star clusters where the player's cities and ships stood
    /// (sampled), the tick its map scale first reached the galactic tier, and the first tick one
    /// of them stood outside its home's star cluster.
    pub space: ClusterReach,
    /// Task 167: what its sea transports carried (sampled).
    pub sea: SeaLift,
    /// Task 169: its units' jumps and drops from orbit.
    pub leaps: Leaps,
    /// Task 215: its space centre and the satellites it launched.
    pub launches: Launches,
    /// Task 173: when it learnt of the enemy, at home and on other worlds, and invaded.
    pub explore: Exploration,
    /// Its cities at the end.
    pub cities_left: usize,
    /// Task 241: how its cities stood over the match (sampled).
    pub spread: Spread,
    /// Its status at the end.
    pub status: Option<rom_sim::PlayerStatus>,
}

/// What a player learnt of its enemies and did about it over a match (task 173), sampled.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Exploration {
    /// The first tick its brain remembered an enemy building anywhere.
    pub first_seen: Option<u64>,
    /// The first tick its brain remembered an enemy building on a world other than its home,
    /// and that world.
    pub first_world: Option<(u64, u32)>,
    /// The first tick a transport of its set off on an invasion.
    pub first_invasion: Option<u64>,
    /// Invasion voyages set off: (ship, tick the stage began).
    pub invasions: std::collections::BTreeSet<(u32, u64)>,
    /// The first tick one of its ground units stood on a world where an enemy city stands,
    /// other than its home.
    pub first_ashore: Option<u64>,
    /// Worlds its space scout had looked over at the end.
    pub surveyed: usize,
    /// The first tick it had ascended (task 76): it owns nothing then.
    pub ascended: Option<u64>,
}

/// Records what each brain knows of its enemies and its invasions (index `i` is player `i + 1`).
fn sample_exploration(
    world: &World,
    brains: &[Brain],
    homes: &[Option<Pos>],
    explore: &mut [Exploration],
) {
    let tick = world.tick();
    for (i, brain) in brains.iter().enumerate() {
        let x = &mut explore[i];
        if world.player_status(brain.player()) == Some(rom_sim::PlayerStatus::Ascended) {
            x.ascended.get_or_insert(tick);
        }
        let home = homes[i].map(|p| p.body);
        for (_, seen) in brain.known_enemies().filter(|(_, e)| e.building) {
            x.first_seen.get_or_insert(tick);
            if Some(seen.pos.body) != home && x.first_world.is_none() {
                x.first_world = Some((tick, seen.pos.body.0));
            }
        }
        for (ship, voyage) in brain.voyages() {
            if voyage.job == rom_ai::Job::Invade && voyage.stage >= 1 {
                x.first_invasion.get_or_insert(voyage.since);
                x.invasions.insert((ship, voyage.since));
            }
        }
    }
    if explore.iter().all(|x| x.first_ashore.is_some()) {
        return;
    }
    // Worlds with a city of each player.
    let mut held: BTreeMap<BodyId, std::collections::BTreeSet<u32>> = BTreeMap::new();
    for brain in brains {
        for city in world.cities(brain.player()) {
            if let Some(e) = world.entity(city) {
                held.entry(e.pos.body).or_default().insert(brain.player().0);
            }
        }
    }
    for e in world.entities() {
        let Some(i) = (e.owner.0 as usize)
            .checked_sub(1)
            .filter(|&i| i < explore.len())
        else {
            continue;
        };
        let et = &world.rules().entity_types[&e.type_id];
        if explore[i].first_ashore.is_some()
            || e.container_id.is_some()
            || et.class != rom_rules::EntityClass::Unit
            || world.is_spacecraft_type(e.type_id)
            || world.orbit(e.id).is_some()
            || Some(e.pos.body) == homes[i].map(|p| p.body)
        {
            continue;
        }
        if held
            .get(&e.pos.body)
            .is_some_and(|owners| owners.iter().any(|o| *o != e.owner.0))
        {
            explore[i].first_ashore = Some(tick);
        }
    }
}

/// The jumps a player's units made and the units it dropped from orbit (task 169).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Leaps {
    /// Jumps begun.
    pub jumps: u64,
    /// Units dropped from orbit.
    pub drops: u64,
    /// The tick of the first jump.
    pub first_jump: Option<u64>,
    /// The tick of the first drop.
    pub first_drop: Option<u64>,
}

/// Counts the jumps and drops begun in the step just taken, for every player (index `i` is
/// player `i + 1`).
fn count_leaps(world: &World, leaps: &mut [Leaps]) {
    let tick = world.tick();
    for (id, leap) in world.leaps() {
        if leap.start + 1 != tick {
            continue;
        }
        let Some(owner) = world.entity(id).map(|e| e.owner.0 as usize) else {
            continue;
        };
        let Some(l) = owner.checked_sub(1).and_then(|i| leaps.get_mut(i)) else {
            continue;
        };
        if leap.drop {
            l.drops += 1;
            l.first_drop.get_or_insert(leap.start);
        } else {
            l.jumps += 1;
            l.first_jump.get_or_insert(leap.start);
        }
    }
}

/// What a player's sea transports carried over a match (task 167), sampled.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SeaLift {
    /// The most sea transports it had at a sample.
    pub transports: usize,
    /// The most units aboard its sea transports at a sample.
    pub aboard: usize,
    /// The most of its land units at a sample standing on the home planet where they could not
    /// walk to its first city: carried over the water.
    pub abroad: usize,
    /// The first sampled tick with such a unit.
    pub first_abroad: Option<u64>,
}

/// Records, for every player (index `i` is player `i + 1`), its sea transports, the units aboard
/// them and its units that ride them (`riders`) standing where they could not walk home (task
/// 167).
fn sample_sea(
    world: &World,
    homes: &[Option<Pos>],
    riders: &std::collections::BTreeSet<DefId>,
    sea: &mut [SeaLift],
) {
    let mut now = vec![SeaLift::default(); sea.len()];
    for e in world.entities() {
        let Some(i) = (e.owner.0 as usize)
            .checked_sub(1)
            .filter(|&i| i < sea.len())
        else {
            continue;
        };
        if world.is_sea_carrier_type(e.type_id) {
            now[i].transports += 1;
            now[i].aboard += world.passengers(e.id).len();
        } else if e.container_id.is_none()
            && riders.contains(&e.type_id)
            && let Some(home) = homes[i]
            && e.pos.body == home.body
            && world.reachable(e.type_id, e.pos, home) == Some(false)
            && world.reachable(e.type_id, e.pos, e.pos) == Some(true)
        {
            now[i].abroad += 1;
        }
    }
    for (s, n) in sea.iter_mut().zip(now) {
        s.transports = s.transports.max(n.transports);
        s.aboard = s.aboard.max(n.aboard);
        s.abroad = s.abroad.max(n.abroad);
        if n.abroad > 0 && s.first_abroad.is_none() {
            s.first_abroad = Some(world.tick());
        }
    }
}

/// A player's space centre and satellites over a match (task 215), sampled.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Launches {
    /// The first sampled tick with a finished building that launches satellites (`et_orbiter`).
    pub centre: Option<u64>,
    /// The first sampled tick with a satellite whose bonus counts (`bonus_cap` above 0) in orbit
    /// (made, on a map without orbits).
    pub satellite: Option<u64>,
    /// The most of its satellites and probes up at a sample.
    pub up: usize,
}

/// Records, for every player (index `i` is player `i + 1`), its space centre and satellites
/// (task 215).
fn sample_launches(world: &World, launches: &mut [Launches]) {
    let rules = world.rules();
    let launches_orbiters = |type_id: DefId| {
        rules
            .production
            .get(&type_id)
            .into_iter()
            .flatten()
            .any(|row| {
                row.mode == rom_rules::ProductionMode::Train
                    && world.orbiter_of(row.product_def_id).is_some()
            })
    };
    let mut up = vec![0; launches.len()];
    let mut centre = vec![false; launches.len()];
    let mut satellite = vec![false; launches.len()];
    for e in world.entities() {
        let Some(i) = (e.owner.0 as usize)
            .checked_sub(1)
            .filter(|&i| i < launches.len())
        else {
            continue;
        };
        if e.build_progress.is_none() && launches_orbiters(e.type_id) {
            centre[i] = true;
        }
        // Up: in an orbit, or made at all on a map without one (a flat test map).
        if let Some(orbiter) = world.orbiter_of(e.type_id)
            && e.build_progress.is_none()
            && (world.orbit(e.id).is_some() || world.body(e.pos.body).is_none())
        {
            up[i] += 1;
            satellite[i] |= orbiter.bonus_cap > 0;
        }
    }
    let tick = world.tick();
    for (i, l) in launches.iter_mut().enumerate() {
        l.up = l.up.max(up[i]);
        if centre[i] {
            l.centre.get_or_insert(tick);
        }
        if satellite[i] {
            l.satellite.get_or_insert(tick);
        }
    }
}

/// Where a player reached among the star clusters (task 163).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClusterReach {
    /// Star clusters where its cities or ships stood at a sample.
    pub clusters: std::collections::BTreeSet<u32>,
    /// First tick at the galactic tier (jumps between clusters open).
    pub galactic: Option<u64>,
    /// First sampled tick with a city or ship outside the home's star cluster.
    pub left_home: Option<u64>,
    /// Systems where its cities or ships stood before the galactic tier.
    pub systems_before: std::collections::BTreeSet<u32>,
}

/// The outcome of a match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchResult {
    /// One entry per player.
    pub players: Vec<PlayerResult>,
    /// State hash of the world after the last tick.
    pub hash: u64,
    /// Ticks run.
    pub ticks: u64,
    /// Task 241: the end of the match, once reached (an ascended win).
    pub end: Option<rom_sim::MatchEnd>,
    /// Wall time of the whole match, in microseconds (not deterministic).
    pub elapsed_us: u128,
}

/// Processor time this thread has used, in microseconds: the kernel's per-thread run time
/// where it is offered, so a busy machine does not inflate the figures; wall time otherwise.
pub fn cpu_micros() -> u128 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    std::fs::read_to_string("/proc/thread-self/schedstat")
        .ok()
        .and_then(|text| text.split_whitespace().next()?.parse::<u128>().ok())
        .map_or_else(
            || START.get_or_init(Instant::now).elapsed().as_micros(),
            |nanos| nanos / 1000,
        )
}

/// The factions of default players: races in id order take turns, each giving its start
/// factions in id order. Chosen through the start-age window, never by key.
fn default_factions(rules: &Rules, players: usize) -> Result<Vec<DefId>, String> {
    let age = rules
        .ages
        .values()
        .min_by_key(|a| (a.ordinal, a.id))
        .ok_or("the rules have no age")?
        .id;
    let mut by_race: BTreeMap<DefId, Vec<DefId>> = BTreeMap::new();
    for faction in rules.playable_start_factions(age) {
        by_race
            .entry(rules.race_of(faction))
            .or_default()
            .push(faction);
    }
    let races: Vec<&Vec<DefId>> = by_race.values().collect();
    if races.is_empty() {
        return Err("the rules have no starting faction".into());
    }
    Ok((0..players)
        .map(|i| {
            let groups = races[i % races.len()];
            groups[(i / races.len()) % groups.len()]
        })
        .collect())
}

/// Neutral player 0 and one player per faction, each on its own team with the starting
/// stock; a difficulty with an income bonus adds its technology.
fn make_players(rules: &Rules, factions: &[DefId], request: &Request) -> Vec<Player> {
    let earliest = rules
        .ages
        .values()
        .min_by_key(|a| (a.ordinal, a.id))
        .map_or(factions[0], |a| a.id);
    let stock: BTreeMap<DefId, i64> = rules
        .resources
        .values()
        .filter(|r| r.kind == ResourceKind::Base)
        .map(|r| (r.id, START_RESOURCES))
        .collect();
    let start_age = request
        .start_age
        .as_deref()
        .and_then(|key| rules.id_of(key))
        .filter(|age| rules.ages.contains_key(age));
    let stock = match start_age {
        Some(_) => stock
            .into_keys()
            .map(|r| (r, RICH_START_RESOURCES))
            .collect(),
        None => stock,
    };
    let player = |id: u32, faction: DefId| Player {
        id: PlayerId(id),
        team: id,
        faction,
        age: start_age.unwrap_or_else(|| {
            rules
                .factions
                .get(&faction)
                .and_then(|f| f.first_age_id)
                .filter(|age| rules.ages.contains_key(age))
                .unwrap_or(earliest)
        }),
        resources: if id == 0 {
            BTreeMap::new()
        } else {
            stock.clone()
        },
        techs: id
            .checked_sub(1)
            .and_then(|i| request.players.get(i as usize))
            .and_then(|(_, difficulty)| rom_ai::handicap_tech(rules, difficulty))
            .map(|tech| (tech, 1))
            .into_iter()
            .collect(),
    };
    std::iter::once(player(0, factions[0]))
        .chain(
            factions
                .iter()
                .enumerate()
                .map(|(i, f)| player(i as u32 + 1, *f)),
        )
        .collect()
}

/// A point beside a city for builder `n`, moved outwards until the ground is buildable.
fn ring_position(world: &World, centre: Pos, n: usize, reach: i64) -> Pos {
    const DIRECTIONS: [(i64, i64); BUILDERS] = [
        (955, 296),
        (14, 1000),
        (-947, 322),
        (-599, -801),
        (577, -817),
    ];
    let (dx, dy) = DIRECTIONS[n % DIRECTIONS.len()];
    (0..6)
        .map(|step| {
            let distance = reach + step * 700;
            world.offset(centre, dx * distance / 1000, dy * distance / 1000)
        })
        .find(|at| {
            world
                .terrain_at(*at)
                .is_some_and(|t| world.rules().terrains[&t].buildable)
        })
        .unwrap_or(centre)
}

/// Reveals the home terrain and places a city and builders for a player near `near`.
fn place_start(world: &mut World, player: PlayerId, near: Pos) -> Result<(), String> {
    world.reveal_terrain(player, near.body);
    let rules = Arc::clone(world.rules());
    let city = world.city_type(player).ok_or("the rules have no city")?;
    let builder = rules
        .entity_types
        .values()
        .find(|et| et.builder.is_some() && et.movement.is_some())
        .ok_or("the rules have no builder")?
        .id;
    let site = world
        .find_city_site(player, near.body, near)
        .ok_or("no room for a starting city")?;
    world
        .place_for_setup(city, player, site)
        .map_err(|e| e.to_string())?;
    let et = &rules.entity_types[&city];
    let reach = et.footprint_w.max(et.footprint_h) * 500 + 1500;
    for n in 0..BUILDERS {
        let at = ring_position(world, site, n, reach);
        world
            .spawn(builder, player, at)
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Builds the world of a match: a generated universe with each race at home, or one map
/// shared by everyone. Victory rules are off: the match runs its full length.
pub fn build_world(
    rules: &Arc<Rules>,
    request: &Request,
) -> Result<(World, Option<Universe>), String> {
    let factions = default_factions(rules, request.players.len())?;
    let options = MatchOptions {
        victories: Default::default(),
        ..MatchOptions::default()
    };
    build_world_with(rules, request, &factions, options)
}

/// Generates the planets ships are ordered to orbit and adds their surfaces, as the
/// application does: a planet is made when it is first visited. Its terrain is known to the
/// players whose ships are bound there.
pub fn generate_visited(world: &mut World, universe: &Universe) -> Result<(), String> {
    let waiting = world.ungenerated_bodies();
    if waiting.is_empty() {
        return Ok(());
    }
    let mut wanted: BTreeMap<BodyId, std::collections::BTreeSet<PlayerId>> = BTreeMap::new();
    for e in world.entities() {
        let Some(order) = e.orders().front().filter(|o| o.kind == "orbit") else {
            continue;
        };
        let body = order.target_pos.map(|p| p.body).or_else(|| {
            let marker = order.target_entity?;
            waiting
                .iter()
                .copied()
                .find(|b| world.body_marker(*b) == Some(marker))
        });
        if let Some(body) = body.filter(|b| waiting.contains(b)) {
            wanted.entry(body).or_default().insert(e.owner);
        }
    }
    let rules = Arc::clone(world.rules());
    for (body, owners) in wanted {
        let planet = universe
            .expand(&rules, body.0)
            .map_err(|e| format!("expanding body {}: {e}", body.0))?;
        world
            .add_surface(
                body,
                &rom_sim::PlanetSurface {
                    surface: planet.surface,
                    terrain: planet.terrain.clone(),
                    nodes: planet.nodes.clone(),
                },
            )
            .map_err(|e| format!("adding the surface of body {}: {e}", body.0))?;
        for owner in owners {
            world.reveal_terrain(owner, body);
        }
    }
    Ok(())
}

/// Builds the world of a match with the given factions (one per player, in player order)
/// and match options.
pub fn build_world_with(
    rules: &Arc<Rules>,
    request: &Request,
    factions: &[DefId],
    options: MatchOptions,
) -> Result<(World, Option<Universe>), String> {
    let factions = factions.to_vec();
    let players = make_players(rules, &factions, request);
    let options = MatchOptions {
        city_area: request.city_area,
        pace: request.pace,
        ..options
    };
    if request.universe {
        let style = match &request.universe_style {
            Some(key) => rules
                .id_of(key)
                .filter(|id| rules.map_styles.contains_key(id))
                .ok_or_else(|| format!("unknown style {key}"))?,
            None => {
                rules
                    .map_styles
                    .values()
                    .filter(|s| s.star_region == rom_rules::StarRegion::Nearest)
                    .max_by(|a, b| a.systems_max.cmp(&b.systems_max).then(b.id.cmp(&a.id)))
                    .ok_or("the rules have no map style")?
                    .id
            }
        };
        let placement = match request.start_placement {
            Some(placement) => placement,
            None => StartPlacement::of_rules(rules).map_err(|e| e.to_string())?,
        };
        let universe = generate_universe_placed(
            rules,
            &UniverseRequest {
                style,
                seed: request.map_seed.unwrap_or(request.seed),
                player_factions: factions.clone(),
            },
            placement,
        )
        .map_err(|e| e.to_string())?;
        let homes: BTreeMap<PlayerId, BodyId> = universe
            .starts
            .iter()
            .enumerate()
            .map(|(i, (body, _))| (PlayerId(i as u32 + 1), BodyId(*body)))
            .collect();
        let mut world = World::from_universe(
            Arc::clone(rules),
            crate::universe_cmd::universe_setup(&universe),
            request.seed,
            players,
            homes,
        )
        .and_then(|w| w.with_match_options(options))
        .map_err(|e| e.to_string())?;
        // Task 258: the planet generator, for a planet generated at random during the match.
        world.set_surface_generator(universe.style, rom_mapgen::generate_surface);
        for (i, (body, start)) in universe.starts.iter().enumerate() {
            let mut near = World::pos_of(*start).map_err(|e| e.to_string())?;
            near.body = BodyId(*body);
            place_start(&mut world, PlayerId(i as u32 + 1), near)?;
        }
        return Ok((world, Some(universe)));
    }
    let style = rules
        .map_styles
        .values()
        .find(|s| s.planets == 1)
        .ok_or("the rules have no one-world map style")?
        .id;
    let side = match (request.side, request.players.len()) {
        (side, _) if side > 0 => side,
        (_, 0..=1) => 128,
        (_, 2) => 160,
        (_, 3..=4) => 192,
        _ => 256,
    };
    let map = generate_fair(
        rules,
        &MapRequest {
            style,
            seed: request.map_seed.unwrap_or(request.seed),
            width: side,
            height: side,
            player_factions: factions,
        },
    )
    .map_err(|e| e.to_string())?;
    let mut world = World::new(Arc::clone(rules), map.grid, request.seed, players)
        .and_then(|w| w.with_match_options(options))
        .map_err(|e| e.to_string())?;
    for node in &map.nodes {
        world
            .spawn(node.entity_type, PlayerId(0), node.pos)
            .map_err(|e| e.to_string())?;
    }
    for (i, start) in map.starts.iter().enumerate() {
        place_start(&mut world, PlayerId(i as u32 + 1), *start)?;
    }
    Ok((world, None))
}

/// Runs a whole match: every player thinks every tick, its orders go through
/// `World::submit`, and the world steps.
pub fn run_match(rules: &Arc<Rules>, request: &Request) -> Result<MatchResult, String> {
    let start = Instant::now();
    let (mut world, universe) = build_world(rules, request)?;
    if let Some(key) = &request.start_age {
        rules
            .id_of(key)
            .filter(|age| rules.ages.contains_key(age))
            .ok_or_else(|| format!("unknown age {key}"))?;
        for player in 1..=request.players.len() as u32 {
            world
                .complete_research_for_setup(PlayerId(player))
                .map_err(|e| e.to_string())?;
        }
    }
    let mut brains = request
        .players
        .iter()
        .enumerate()
        .map(|(i, (profile, difficulty))| {
            Brain::new(
                Arc::clone(rules),
                PlayerId(i as u32 + 1),
                profile,
                difficulty,
                request.seed,
            )
            .map(|mut brain| {
                brain.set_city_spacing(request.city_spacing);
                brain.set_city_spacing_strict(request.city_spacing_strict);
                brain
            })
            .map_err(|e| e.to_string())
        })
        .collect::<Result<Vec<_>, _>>()?;
    let resources: Vec<DefId> = rules
        .resources
        .values()
        .filter(|r| r.kind == ResourceKind::Base)
        .map(|r| r.id)
        .collect();
    let period = rules
        .constant("economy.income_period_ticks")
        .unwrap_or(1)
        .max(1);
    let count = brains.len();
    let mut gathered = vec![0_i64; count];
    let mut rejections: Vec<BTreeMap<String, u64>> = vec![BTreeMap::new(); count];
    let mut think_us = vec![0_u128; count];
    let mut max_think_us = vec![0_u128; count];
    let mut ages: Vec<(DefId, Vec<u64>)> = brains
        .iter()
        .map(|b| {
            let age = world
                .players()
                .find(|p| p.id == b.player())
                .map(|p| p.age)
                .expect("every brain has a player");
            (age, Vec::new())
        })
        .collect();
    let mut reach = vec![ClusterReach::default(); count];
    let mut sea = vec![SeaLift::default(); count];
    let mut launches = vec![Launches::default(); count];
    let mut leaps = vec![Leaps::default(); count];
    let mut spread = vec![Spread::default(); count];
    let ids: Vec<PlayerId> = brains.iter().map(|b| b.player()).collect();
    let mut explore = vec![Exploration::default(); count];
    // Task 167: where each player's first city stands, and whether they can walk to each other.
    let homes: Vec<Option<Pos>> = brains
        .iter()
        .map(|b| {
            world
                .cities(b.player())
                .first()
                .and_then(|id| world.entity(*id))
                .map(|e| e.pos)
        })
        .collect();
    let riders: std::collections::BTreeSet<DefId> = rules
        .entity_types
        .keys()
        .copied()
        .filter(|t| {
            rules
                .entity_types
                .keys()
                .any(|c| world.is_sea_carrier_type(*c) && world.may_ride(*c, *t))
        })
        .collect();
    let walker = rules.entity_types.values().find(|t| {
        t.class == rom_rules::EntityClass::Unit
            && t.builder.is_some()
            && t.movement.is_some()
            && world.reachable(
                t.id,
                homes[0].unwrap_or_default(),
                homes[0].unwrap_or_default(),
            ) == Some(true)
    });
    for (i, a) in homes.iter().enumerate() {
        for (j, b) in homes.iter().enumerate().skip(i + 1) {
            if let (Some(a), Some(b), Some(w)) = (a, b, walker) {
                println!(
                    "landmass players={},{} same_planet={} walkable={}",
                    i + 1,
                    j + 1,
                    a.body == b.body,
                    world.reachable(w.id, *a, *b) == Some(true)
                );
            }
        }
    }
    // Where each capital stands (the movie picks its seed by this): the distance between the
    // first two, and the resource nodes within 40 tiles of each, by resource.
    for (i, home) in homes.iter().enumerate() {
        let Some(home) = home else { continue };
        let apart = homes
            .iter()
            .enumerate()
            .find(|(j, h)| *j != i && h.is_some())
            .and_then(|(_, h)| h.as_ref())
            .and_then(|other| world.vector(*home, *other))
            .map_or(-1, |(dx, dy)| (dx as f64).hypot(dy as f64) as i64 / 1000);
        let mut near: std::collections::BTreeMap<String, u32> = std::collections::BTreeMap::new();
        for e in world.entities() {
            let Some(node) = rules
                .entity_types
                .get(&e.type_id)
                .and_then(|t| t.node.as_ref())
            else {
                continue;
            };
            if e.pos.body == home.body
                && e.pos.face == home.face
                && (e.pos.x - home.x).abs() < 40_000
                && (e.pos.y - home.y).abs() < 40_000
            {
                *near
                    .entry(rules.key(node.resource_id).to_owned())
                    .or_default() += 1;
            }
        }
        println!(
            "start player={} face={} at={},{} tiles_to_other={apart} nodes_within_40={near:?}",
            i + 1,
            home.face,
            home.x / 1000,
            home.y / 1000
        );
    }
    let home_cluster: Vec<Option<u32>> = (0..count)
        .map(|i| {
            let body = universe.as_ref()?.starts.get(i)?.0;
            world.system_cluster(world.body(BodyId(body))?.system)
        })
        .collect();
    for tick in 0..request.ticks {
        for (i, brain) in brains.iter_mut().enumerate() {
            if brain.thinks_at(tick) {
                let before = cpu_micros();
                let commands = brain.think(&world, tick);
                let spent = cpu_micros().saturating_sub(before);
                think_us[i] += spent;
                max_think_us[i] = max_think_us[i].max(spent);
                for command in commands {
                    match world.submit(command.clone()) {
                        Ok(_) => brain.accepted(),
                        Err(error) => {
                            *rejections[i].entry(error.to_string()).or_default() += 1;
                            brain.rejected(&command, &error, tick);
                        }
                    }
                }
            }
        }
        rom_ai::run_governors(&mut world);
        world.step();
        count_leaps(&world, &mut leaps);
        if tick % SPREAD_TICKS == 0 {
            sample_spread(&world, &ids, request.city_spacing, &mut spread);
        }
        if tick % SAMPLE_TICKS == 0 {
            sample_sea(&world, &homes, &riders, &mut sea);
            sample_launches(&world, &mut launches);
            sample_exploration(&world, &brains, &homes, &mut explore);
        }
        if let Some(universe) = &universe
            && tick % SAMPLE_TICKS == 0
        {
            generate_visited(&mut world, universe)?;
            sample_clusters(&world, &home_cluster, &mut reach);
        }
        for (i, brain) in brains.iter().enumerate() {
            let Some(player) = world.players().find(|p| p.id == brain.player()) else {
                continue;
            };
            if player.age != ages[i].0 {
                ages[i].0 = player.age;
                ages[i].1.push(world.tick());
            }
            if request.trace > 0
                && world.tick() % request.trace == 0
                && let Some(summary) = brain.summary(&world)
            {
                let economy: Vec<String> = resources
                    .iter()
                    .map(|r| {
                        let income = world.income(brain.player(), *r);
                        format!(
                            "{}={}+{}{}",
                            rules.key(*r),
                            player.resources.get(r).copied().unwrap_or(0),
                            income.effective,
                            if income.capped { "!" } else { "" }
                        )
                    })
                    .collect();
                // Task 173: the space scout, the worlds it looked over and the invasion.
                let scout = brain
                    .armies()
                    .find(|(role, _)| *role == rom_ai::Role::Survey)
                    .map(|(_, a)| a.clone())
                    .unwrap_or_default();
                let at = scout
                    .members
                    .iter()
                    .next()
                    .and_then(|id| world.entity(rom_sim::EntityId(*id)))
                    .map_or("-".to_owned(), |e| {
                        world.orbit(e.id).map_or(format!("{}", e.pos.body.0), |o| {
                            format!("orbit:{}", o.body.0)
                        })
                    });
                let surveyed: Vec<String> = brain
                    .surveyed_worlds()
                    .map(|(body, tick)| format!("{body}@{tick}"))
                    .collect();
                let mut known: BTreeMap<u32, (usize, usize)> = BTreeMap::new();
                for (_, e) in brain.known_enemies() {
                    let k = known.entry(e.pos.body.0).or_default();
                    if e.building {
                        k.0 += 1;
                    } else {
                        k.1 += 1;
                    }
                }
                let known: Vec<String> = known
                    .iter()
                    .map(|(body, (b, u))| format!("{body}:{b}b{u}u"))
                    .collect();
                let voyages: Vec<String> = brain
                    .voyages()
                    .map(|(ship, v)| format!("{ship}:{:?}{}>{}", v.job, v.stage, v.body))
                    .collect();
                let main = brain
                    .armies()
                    .filter(|(role, _)| matches!(role, rom_ai::Role::Attack | rom_ai::Role::Escort))
                    .map(|(role, a)| {
                        format!(
                            "{role:?}:{:?}{}>{}",
                            a.phase,
                            a.members.len(),
                            a.target.map_or("-".to_owned(), |t| t.to_string())
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("/");
                let invading = brain
                    .armies()
                    .find(|(role, _)| *role == rom_ai::Role::Invade)
                    .map_or(0, |(_, a)| a.members.len());
                println!(
                    "survey tick={} player={} scout={} at={} target={} points={:b} surveyed={} invading={} known={} main={} voyages={}",
                    world.tick(),
                    brain.player().0,
                    scout
                        .members
                        .iter()
                        .next()
                        .map_or("-".to_owned(), |id| id.to_string()),
                    at,
                    scout.target.map_or("-".to_owned(), |b| b.to_string()),
                    scout.peak,
                    if surveyed.is_empty() {
                        "-".to_owned()
                    } else {
                        surveyed.join(",")
                    },
                    invading,
                    if known.is_empty() {
                        "-".to_owned()
                    } else {
                        known.join(",")
                    },
                    main,
                    if voyages.is_empty() {
                        "-".to_owned()
                    } else {
                        voyages.join(",")
                    },
                );
                println!(
                    "trace tick={} player={} age={} pop={}/{} workers={} idle={} military={} cities={} buildings={} techs={} {}",
                    world.tick(),
                    brain.player().0,
                    summary.age_ordinal,
                    summary.pop_used,
                    summary.pop_cap,
                    summary.workers,
                    summary.idle_workers,
                    summary.military,
                    summary.cities,
                    summary.buildings,
                    summary.techs,
                    economy.join(" ")
                );
            }
            if tick % SAMPLE_TICKS == 0 {
                gathered[i] += resources
                    .iter()
                    .map(|r| world.income(brain.player(), *r).effective)
                    .sum::<i64>()
                    * SAMPLE_TICKS as i64;
            }
        }
    }
    let players = brains
        .iter()
        .enumerate()
        .map(|(i, brain)| {
            let summary = brain
                .summary(&world)
                .ok_or("a player is missing from the world")?;
            let faction = world
                .players()
                .find(|p| p.id == brain.player())
                .map(|p| p.faction)
                .ok_or("a player is missing from the world")?;
            let stats = brain.stats();
            Ok(PlayerResult {
                player: brain.player(),
                profile: brain.profile_key().into(),
                difficulty: brain.difficulty_key().into(),
                faction: rules.key(faction).into(),
                age: rules.key(summary.age).into(),
                age_ordinal: summary.age_ordinal,
                age_ticks: ages[i].1.clone(),
                cities: summary.cities,
                buildings: summary.buildings,
                units: summary.units,
                workers: summary.workers,
                military: summary.military,
                techs: summary.techs,
                gathered: gathered[i] / period,
                orders: stats.orders,
                rejected: stats.rejected,
                max_reject_streak: stats.max_reject_streak,
                rejections: rejections[i].clone(),
                thinks: stats.thinks,
                think_us: think_us[i],
                max_think_us: max_think_us[i],
                space: reach[i].clone(),
                sea: sea[i].clone(),
                launches: launches[i].clone(),
                leaps: leaps[i].clone(),
                explore: Exploration {
                    surveyed: brain.surveyed_worlds().count(),
                    ..explore[i].clone()
                },
                cities_left: world.cities(brain.player()).len(),
                spread: spread[i],
                status: world.player_status(brain.player()),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(MatchResult {
        players,
        hash: world.hash(),
        ticks: world.tick(),
        end: world.match_end(),
        elapsed_us: start.elapsed().as_micros(),
    })
}

/// Records, for every player (index `i` is player `i + 1`), the star clusters of the systems
/// where its cities and ships stand, when it first reaches the galactic tier and when it first
/// stands outside its home's cluster.
/// How a player's cities stood over a match (task 241), sampled every `SPREAD_TICKS` ticks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Spread {
    /// Most cities it had at once (automated colonies included).
    pub peak_cities: usize,
    /// Smallest distance, in milli-tiles, from one of its cities to any other city on the same
    /// body, its own or another player's.
    pub nearest: Option<u64>,
    /// Most of its cities at once with another city closer than the brains' own spacing
    /// (`Request::city_spacing`; 0 without one).
    pub crowded: usize,
    /// Largest economic radius of one of its cities, in milli-tiles.
    pub area_max: i64,
    /// The side it took when it ascended (the last one, if it ascended again).
    pub side: Option<rom_sim::Side>,
}

/// Ticks between samples of the cities' spread.
const SPREAD_TICKS: u64 = 1000;

/// Adds the present to every player's [`Spread`].
fn sample_spread(world: &World, players: &[PlayerId], spacing: Option<i64>, spread: &mut [Spread]) {
    for (player, s) in players.iter().zip(spread.iter_mut()) {
        let cities = world.cities(*player);
        s.peak_cities = s.peak_cities.max(cities.len());
        if let Some(d) = nearest_city(world, *player) {
            s.nearest = Some(s.nearest.map_or(d, |n| n.min(d)));
        }
        if let Some(d) = spacing {
            s.crowded = s.crowded.max(crowded(world, *player, d));
        }
        let area = cities
            .iter()
            .map(|c| world.city_economic_radius(*c))
            .max()
            .unwrap_or(0);
        s.area_max = s.area_max.max(area);
        if let Some(side) = world.side(*player) {
            s.side = Some(side);
        }
    }
}

/// The smallest distance from one of `player`'s cities to any other city on the same body
/// (task 241), as the simulation measures it; `None` without such a pair in reach.
fn nearest_city(world: &World, player: PlayerId) -> Option<u64> {
    let all: Vec<(rom_sim::EntityId, Pos)> = world
        .players()
        .flat_map(|p| world.cities(p.id))
        .filter_map(|id| world.entity(id).map(|e| (id, e.pos)))
        .collect();
    world
        .cities(player)
        .into_iter()
        .filter_map(|id| world.entity(id).map(|e| (id, e.pos)))
        .flat_map(|(id, pos)| {
            all.iter()
                .filter(move |(other, _)| *other != id)
                .filter_map(move |(_, at)| world.distance(pos, *at))
        })
        .min()
}

/// How many of `player`'s cities have another city closer than `spacing` on the same body
/// (task 241).
fn crowded(world: &World, player: PlayerId, spacing: i64) -> usize {
    let all: Vec<(rom_sim::EntityId, Pos)> = world
        .players()
        .flat_map(|p| world.cities(p.id))
        .filter_map(|id| world.entity(id).map(|e| (id, e.pos)))
        .collect();
    world
        .cities(player)
        .into_iter()
        .filter_map(|id| world.entity(id).map(|e| (id, e.pos)))
        .filter(|(id, pos)| {
            all.iter().any(|(other, at)| {
                other != id
                    && world
                        .distance(*pos, *at)
                        .is_some_and(|d| d < spacing.max(0) as u64)
            })
        })
        .count()
}

fn sample_clusters(world: &World, home: &[Option<u32>], reach: &mut [ClusterReach]) {
    for (i, r) in reach.iter_mut().enumerate() {
        if r.galactic.is_none()
            && world.space_rank(PlayerId(i as u32 + 1)) >= rom_rules::CLUSTER_JUMP_RANK
        {
            r.galactic = Some(world.tick());
        }
    }
    for e in world.entities() {
        let Some(i) = (e.owner.0 as usize)
            .checked_sub(1)
            .filter(|&i| i < reach.len())
        else {
            continue;
        };
        let Some(cluster) = world
            .body(e.pos.body)
            .and_then(|b| world.system_cluster(b.system))
        else {
            continue;
        };
        let r = &mut reach[i];
        r.clusters.insert(cluster);
        if r.galactic.is_none()
            && let Some(system) = world.body(e.pos.body).map(|b| b.system)
        {
            r.systems_before.insert(system);
        }
        if Some(cluster) != home[i] && r.left_home.is_none() {
            r.left_home = Some(world.tick());
        }
    }
}

/// Parses `profile[:difficulty],...`.
pub fn parse_players(value: &str) -> Result<Vec<(String, String)>, String> {
    value
        .split(',')
        .map(|entry| {
            let (profile, difficulty) =
                entry.split_once(':').unwrap_or((entry, DEFAULT_DIFFICULTY));
            if profile.is_empty() || difficulty.is_empty() {
                return Err(format!(
                    "bad player {entry:?}; expected profile[:difficulty]"
                ));
            }
            Ok((profile.to_string(), difficulty.to_string()))
        })
        .collect()
}

/// Checks that every profile and difficulty exists in the rules, naming the known ones.
pub fn check_players(rules: &Rules, players: &[(String, String)]) -> Result<(), String> {
    for (profile, difficulty) in players {
        if !rules.ai_profiles.contains_key(profile) {
            let known: Vec<&str> = rules.ai_profiles.keys().map(String::as_str).collect();
            return Err(format!(
                "unknown profile {profile}; known: {}",
                known.join(", ")
            ));
        }
        if !rules.ai_difficulties.contains_key(difficulty) {
            let mut known: Vec<_> = rules.ai_difficulties.values().collect();
            known.sort_by_key(|d| d.rank);
            let known: Vec<&str> = known.iter().map(|d| d.key.as_str()).collect();
            return Err(format!(
                "unknown difficulty {difficulty}; known: {}",
                known.join(", ")
            ));
        }
    }
    Ok(())
}

/// Reads `--city-area on|off` (task 158).
pub fn parse_city_area(text: &str) -> Result<CityArea, String> {
    CityArea::parse(text).ok_or_else(|| format!("--city-area expects on or off, got {text:?}"))
}

/// Reads `--gather-rate <pct>` (tasks 159, 183): one of [`EconomyPace::GATHER_RATES`], 100 to 1.
pub fn parse_gather_rate(text: &str) -> Result<u32, String> {
    EconomyPace::parse_gather_rate(text).ok_or_else(|| {
        format!(
            "--gather-rate expects one of {} (percent), got {text:?}",
            EconomyPace::gather_rate_choices()
        )
    })
}

/// Reads `--research-speed <pct>` (tasks 159, 166, 183): one of
/// [`EconomyPace::RESEARCH_SPEEDS`], 1000 to 1, and gives the research time it stands for
/// (25 → 400, 1 → 10 000).
pub fn parse_research_speed(text: &str) -> Result<u32, String> {
    EconomyPace::parse_research_speed(text).ok_or_else(|| {
        format!(
            "--research-speed expects one of {} (percent), got {text:?}",
            EconomyPace::research_speed_choices()
        )
    })
}

/// Runs the subcommand with the arguments after `ai-match`.
pub fn run(mut args: impl Iterator<Item = String>) -> Result<(), Box<dyn std::error::Error>> {
    let (mut db, mut seed, mut players, mut ticks) = (None, None, None, None);
    let mut trace = 0;
    let mut universe = false;
    let mut city_area = CityArea::default();
    let mut pace = EconomyPace::default();
    let (mut style, mut start_age, mut start_placement) = (None, None, None);
    let mut city_spacing = None;
    let mut city_spacing_strict = false;
    while let Some(flag) = args.next() {
        if flag == "--universe" {
            universe = true;
            continue;
        }
        if flag == "--city-spacing-strict" {
            city_spacing_strict = true;
            continue;
        }
        let value = args
            .next()
            .ok_or_else(|| format!("missing value for {flag}"))?;
        match flag.as_str() {
            "--db" => db = Some(PathBuf::from(value)),
            "--seed" => seed = Some(value.parse::<u64>()?),
            "--players" => players = Some(parse_players(&value)?),
            "--ticks" => ticks = Some(value.parse::<u64>()?),
            "--trace" => trace = value.parse::<u64>()?,
            "--city-area" => city_area = parse_city_area(&value)?,
            "--gather-rate" => pace.gather_rate = parse_gather_rate(&value)?,
            "--research-speed" => pace.research_time = parse_research_speed(&value)?,
            "--style" => style = Some(value),
            "--start-age" => start_age = Some(value),
            "--city-spacing" => city_spacing = Some(value.parse::<i64>()?),
            "--start-placement" => {
                start_placement = Some(StartPlacement::parse(&value).ok_or_else(|| {
                    format!("--start-placement expects separate or together, got {value:?}")
                })?)
            }
            _ => return Err(format!("unknown argument: {flag}").into()),
        }
    }
    let request = Request {
        seed: seed.ok_or(USAGE)?,
        players: players.ok_or(USAGE)?,
        ticks: ticks.ok_or(USAGE)?,
        universe,
        trace,
        side: 0,
        map_seed: None,
        universe_style: style,
        start_placement,
        city_area,
        pace,
        start_age,
        city_spacing,
        city_spacing_strict,
    };
    let conn = rusqlite::Connection::open_with_flags(
        db.ok_or(USAGE)?,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    let rules = Arc::new(Rules::load(&conn)?);
    check_players(&rules, &request.players)?;
    let result = run_match(&rules, &request)?;
    for p in &result.players {
        let ages: Vec<String> = p.age_ticks.iter().map(u64::to_string).collect();
        println!(
            "player={} profile={} difficulty={} faction={} age={} age_ordinal={} cities={} buildings={} units={} workers={} military={} techs={} gathered={} orders={} rejected={} max_reject_streak={} age_ticks={}",
            p.player.0,
            p.profile,
            p.difficulty,
            p.faction,
            p.age,
            p.age_ordinal,
            p.cities,
            p.buildings,
            p.units,
            p.workers,
            p.military,
            p.techs,
            p.gathered,
            p.orders,
            p.rejected,
            p.max_reject_streak,
            if ages.is_empty() {
                "-".into()
            } else {
                ages.join("/")
            },
        );
        if !p.space.clusters.is_empty() {
            let tick = |t: Option<u64>| t.map_or("-".to_owned(), |t| t.to_string());
            println!(
                "space player={} clusters={} systems_before_galactic={} galactic_tick={} \
                 left_home_cluster_tick={}",
                p.player.0,
                p.space.clusters.len(),
                p.space.systems_before.len(),
                tick(p.space.galactic),
                tick(p.space.left_home)
            );
        }
    }
    for p in &result.players {
        println!(
            "spacing player={} peak_cities={} nearest_city={} crowded_max={} area_max={} side={}",
            p.player.0,
            p.spread.peak_cities,
            p.spread.nearest.map_or("-".to_owned(), |d| d.to_string()),
            p.spread.crowded,
            p.spread.area_max,
            p.spread.side.map_or("-".to_owned(), |s| format!("{s:?}"))
        );
    }
    for p in &result.players {
        println!(
            "sea player={} transports={} aboard_max={} abroad_max={} first_abroad_tick={}",
            p.player.0,
            p.sea.transports,
            p.sea.aboard,
            p.sea.abroad,
            p.sea.first_abroad.map_or("-".to_owned(), |t| t.to_string())
        );
    }
    for p in &result.players {
        let tick = |t: Option<u64>| t.map_or("-".to_owned(), |t| t.to_string());
        println!(
            "launches player={} space_centre_tick={} satellite_tick={} up_max={}",
            p.player.0,
            tick(p.launches.centre),
            tick(p.launches.satellite),
            p.launches.up
        );
    }
    for p in &result.players {
        let tick = |t: Option<u64>| t.map_or("-".to_owned(), |t| t.to_string());
        println!(
            "leaps player={} jumps={} first_jump_tick={} dropped={} first_drop_tick={}",
            p.player.0,
            p.leaps.jumps,
            tick(p.leaps.first_jump),
            p.leaps.drops,
            tick(p.leaps.first_drop)
        );
    }
    for p in &result.players {
        let tick = |t: Option<u64>| t.map_or("-".to_owned(), |t| t.to_string());
        let x = &p.explore;
        println!(
            "explore player={} first_enemy_seen_tick={} first_enemy_world_tick={} \
             first_enemy_world={} first_invasion_tick={} invasions={} first_ashore_tick={} \
             worlds_surveyed={} first_ascended_tick={}",
            p.player.0,
            tick(x.first_seen),
            tick(x.first_world.map(|(t, _)| t)),
            x.first_world
                .map_or("-".to_owned(), |(_, body)| body.to_string()),
            tick(x.first_invasion),
            x.invasions.len(),
            tick(x.first_ashore),
            x.surveyed,
            tick(x.ascended),
        );
    }
    // Victory rules are off: the winner is the only player with cities left, if there is one.
    let standing: Vec<u32> = result
        .players
        .iter()
        .filter(|p| p.cities_left > 0)
        .map(|p| p.player.0)
        .collect();
    let cities: Vec<String> = result
        .players
        .iter()
        .map(|p| p.cities_left.to_string())
        .collect();
    let statuses: Vec<String> = result
        .players
        .iter()
        .map(|p| p.status.map_or("-".to_owned(), |s| format!("{s:?}")))
        .collect();
    println!(
        "outcome cities={} status={} winner={}",
        cities.join("/"),
        statuses.join("/"),
        match standing.as_slice() {
            [one] => one.to_string(),
            _ => "none".to_owned(),
        }
    );
    for p in &result.players {
        for (reason, count) in &p.rejections {
            println!(
                "rejected player={} count={count} reason={reason}",
                p.player.0
            );
        }
    }
    if let Some(end) = &result.end {
        println!("end tick={} reason={:?}", end.tick, end.reason);
    }
    println!(
        "ai-match seed={} players={} ticks={} universe={} hash={:016x}",
        request.seed,
        request.players.len(),
        result.ticks,
        request.universe,
        result.hash
    );
    // Timing depends on the machine, so it stays off the reproducible output.
    let ticks = u128::from(result.ticks.max(1));
    for p in &result.players {
        eprintln!(
            "think player={} thinks={} total_ms={}.{:03} mean_us={} max_us={} per_tick_us={}",
            p.player.0,
            p.thinks,
            p.think_us / 1000,
            p.think_us % 1000,
            p.think_us / u128::from(p.thinks.max(1)),
            p.max_think_us,
            p.think_us / ticks,
        );
    }
    let think: u128 = result.players.iter().map(|p| p.think_us).sum();
    eprintln!(
        "ai-match elapsed={}.{:03}s cpu={}.{:03}s think={}.{:03}s think_per_tick_us={}",
        result.elapsed_us / 1_000_000,
        result.elapsed_us / 1000 % 1000,
        cpu_micros() / 1_000_000,
        cpu_micros() / 1000 % 1000,
        think / 1_000_000,
        think / 1000 % 1000,
        think / ticks,
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rom_rules::build_rules_db;

    fn rules() -> Arc<Rules> {
        let db = build_rules_db(
            include_str!("../../../db/schema.sql"),
            include_str!("../../../db/seed.sql"),
        )
        .unwrap();
        Arc::new(Rules::load(&db).unwrap())
    }

    /// Task 163: computer players in the Starfaring Age (the interstellar tier) keep to their
    /// home's star cluster: no voyage they ask for is refused for crossing to another cluster,
    /// and none of their cities or ships stands outside it.
    #[test]
    fn computer_players_keep_to_their_cluster_before_the_galactic_tier() {
        let rules = rules();
        let request = Request {
            seed: 3,
            players: vec![
                ("balanced".into(), "moderate".into()),
                ("balanced".into(), "moderate".into()),
            ],
            ticks: 3000,
            universe: true,
            trace: 0,
            side: 0,
            map_seed: None,
            universe_style: Some("map.sector".into()),
            start_placement: None,
            city_area: CityArea::default(),
            pace: EconomyPace {
                research_time: 2000,
                ..EconomyPace::default()
            },
            start_age: Some("age.expansion".into()),
            city_spacing: None,
            city_spacing_strict: false,
        };
        let result = run_match(&rules, &request).unwrap();
        let closed = rom_sim::SimError::ClusterClosed.to_string();
        for p in &result.players {
            assert!(!p.rejections.contains_key(&closed), "{:?}", p.rejections);
            assert_eq!(p.space.galactic, None);
            assert_eq!(p.space.left_home, None);
            assert_eq!(p.space.clusters.len(), 1);
        }
    }

    /// Task 183: every command that takes the pace (`ai-match`, `duel`, `replay`, `serve`)
    /// accepts 1 % gathering and 1 % research speed.
    #[test]
    fn the_slowest_pace_parses() {
        assert_eq!(parse_gather_rate("1"), Ok(1));
        assert_eq!(parse_research_speed("1"), Ok(10_000));
        assert_eq!(parse_research_speed("5"), Ok(2000));
        let refused = parse_gather_rate("3").unwrap_err();
        assert!(refused.contains("100, 50, 25, 10, 5, 2 or 1"), "{refused}");
        let refused = parse_research_speed("2").unwrap_err();
        assert!(refused.contains("10, 5 or 1"), "{refused}");
    }

    #[test]
    fn players_are_parsed_with_a_default_difficulty() {
        assert_eq!(
            parse_players("balanced:tough,builder").unwrap(),
            vec![
                ("balanced".to_string(), "tough".to_string()),
                ("builder".to_string(), DEFAULT_DIFFICULTY.to_string())
            ]
        );
        assert!(parse_players("balanced:").is_err());
        assert!(parse_players(",").is_err());
    }

    #[test]
    fn a_match_repeats_and_every_player_starts_alike() {
        let rules = rules();
        let request = Request {
            seed: 4,
            players: vec![
                ("balanced".into(), "tougher".into()),
                ("rusher".into(), "tougher".into()),
            ],
            ticks: 600,
            universe: false,
            trace: 0,
            side: 0,
            map_seed: None,
            universe_style: None,
            start_placement: None,
            city_area: CityArea::default(),
            pace: EconomyPace::default(),
            start_age: None,
            city_spacing: None,
            city_spacing_strict: false,
        };
        let (world, _) = build_world(&rules, &request).unwrap();
        for player in [PlayerId(1), PlayerId(2)] {
            assert_eq!(world.cities(player).len(), 1);
            let units = world.entities().filter(|e| e.owner == player).count();
            assert_eq!(units, 1 + BUILDERS);
        }
        let (first, second) = (
            run_match(&rules, &request).unwrap(),
            run_match(&rules, &request).unwrap(),
        );
        assert_eq!(first.hash, second.hash);
        assert_eq!(first.ticks, 600);
        for (a, b) in first.players.iter().zip(&second.players) {
            assert!(a.orders > 0);
            assert_eq!(
                (a.orders, a.buildings, a.units, a.gathered),
                (b.orders, b.buildings, b.units, b.gathered)
            );
        }
    }
}
