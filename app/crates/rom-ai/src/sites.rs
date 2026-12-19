// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Where to build: candidate tiles around own cities, filtered cheaply against what the
//! player knows, then confirmed with the simulation's own placement preview.

use crate::{
    catalogue::SEARCH_TILES,
    memory::EnemySighting,
    view::{Cell, City, View, cell_of, threat_map},
};
use rom_rules::{DefId, EntityType, LimitScope, PlacementKind};
use rom_sim::{EntityId, Pos};
use std::collections::{BTreeMap, BTreeSet};

/// Placement previews one thought may ask the simulation for; each costs the simulation a
/// pass over every entity.
const PREVIEWS: usize = 4;
/// Tile lookups one thought may spend on looking for sites.
const LOOKUPS: usize = 60_000;
/// Radius, in tiles, in which a new city's surroundings are valued.
const CITY_VALUE_TILES: i32 = 10;
/// Tile lookups one search for a spot to keep (`free_spot`) may spend, apart from the
/// thought's allowance: a player with many cities spent that on its node sites, and its energy
/// site found no room all match. Six crowded towns took ten thousand.
const SPOT_LOOKUPS: usize = LOOKUPS;
/// Tiles around node terrain kept for the first gather site of its resource: room for a
/// footprint beside the deposit.
const MARGIN_TILES: i32 = 4;

/// Tiles between the spots a search for an automated colony's site tries (task 219).
const COLONY_STEP: i32 = 4;
/// Tile lookups one search for an automated colony's site may spend, apart from the thought's
/// allowance: in a grown town the wishes before it spent that every thought (task 219).
const COLONY_LOOKUPS: usize = 2 * LOOKUPS;
/// Spots whose room is weighed in one search for an automated colony's site.
const COLONY_WEIGHED: usize = 64;
/// Width, in tiles, of the ring beyond a wider city spacing (`Brain::set_city_spacing`) searched
/// for another city's site: as wide as the ring the rules' spacing leaves (20 to 34 tiles).
const WIDE_RING_TILES: i32 = 14;
/// Milli-tiles a spot may move when its footprint snaps to the tiles, and then some.
const SNAP_SLACK: i64 = 1500;

/// Slots a node site hard by another building must gain over the best spot with a lane
/// around it (or half as many again, if more) before it is preferred.
const TIGHT_GAIN: i64 = 3;

/// The result of a site search.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Site {
    /// A confirmed site.
    At(Pos),
    /// Nothing the player knows of will do.
    Nowhere,
    /// The thought's preview budget ran out before the search was finished.
    Later,
}

/// A tile: body, face, x, y.
type Tile = (u32, u8, i32, i32);

/// Known obstacles and dangers, plus what this thought has already planned to build.
#[derive(Debug, Default)]
pub(crate) struct Ground {
    /// Tiles under known buildings.
    taken: BTreeSet<Tile>,
    /// The same tiles and a one-tile lane around them.
    lanes: BTreeSet<Tile>,
    /// Known enemy strength per coarse cell.
    pub threat: BTreeMap<Cell, i64>,
    /// Buildings planned during this thought: line root and city.
    planned: Vec<(DefId, Option<EntityId>)>,
    /// Footprints kept free for gather sites drawn from a node terrain, and for the first site
    /// that earns a resource by itself (energy, task 209), by tile: the site type each is kept
    /// for, and how firmly (`Hold`).
    reserved: BTreeMap<Tile, (DefId, Hold)>,
    /// Spots kept with their lane for a site of a type (`reserve_with_lane`): its search
    /// tries them first.
    kept: BTreeMap<DefId, Pos>,
    /// Whether the reservations of this thought have been made.
    pub reserved_done: bool,
    /// Ground near the node terrain of a resource the player has no gather site for yet
    /// (rock before the first mine): other buildings keep off it, so the site still has a
    /// place when its age comes.
    margin: BTreeSet<Tile>,
    /// Placement previews asked of the simulation during this thought.
    previews: std::cell::Cell<usize>,
    /// Tile lookups spent on site searches during this thought.
    lookups: std::cell::Cell<usize>,
}

/// The snapped centre of a footprint of `size` tiles requested at `coordinate`, as the
/// simulation snaps it.
fn snap(coordinate: i32, size: i64) -> i32 {
    ((i64::from(coordinate) - size * 500 + 500).div_euclid(1000) * 1000 + size * 500) as i32
}

/// First tile and extent of a footprint centred at `pos`.
fn footprint(et: &EntityType, pos: Pos) -> (i32, i32, i32, i32) {
    let (w, h) = (et.footprint_w.max(1), et.footprint_h.max(1));
    (
        (i64::from(pos.x) - w * 500).div_euclid(1000) as i32,
        (i64::from(pos.y) - h * 500).div_euclid(1000) as i32,
        w as i32,
        h as i32,
    )
}

impl Ground {
    /// Collects obstacles from own buildings and remembered enemy buildings.
    pub fn new(view: &View<'_>, enemies: &BTreeMap<u32, EnemySighting>) -> Self {
        let mut ground = Self {
            threat: threat_map(view.rules, enemies),
            ..Self::default()
        };
        for e in &view.own {
            if view.is_building(e.type_id) {
                ground.occupy(&view.rules.entity_types[&e.type_id], e.pos);
            }
        }
        for enemy in enemies.values().filter(|e| e.building) {
            if let Some(et) = view.rules.entity_types.get(&enemy.type_id) {
                ground.occupy(et, enemy.pos);
            }
        }
        ground.keep_margins(view);
        ground
    }

    /// Marks the ground within `MARGIN_TILES` of node terrain around each city, for every
    /// node terrain whose resource has no gather site of the player yet.
    fn keep_margins(&mut self, view: &View<'_>) {
        let rules = view.rules;
        let terrains: BTreeSet<DefId> = view
            .cat
            .gather_sites
            .values()
            .filter(|sites| sites.iter().all(|s| view.line_count(*s) == 0))
            .flatten()
            .filter(|s| rules.is_available(**s, view.faction))
            .filter_map(|s| rules.entity_types[s].gather_site.as_ref())
            .filter(|g| g.slots_per_node > 0)
            .filter_map(|g| g.needs_node_terrain_id)
            .collect();
        if terrains.is_empty() {
            return;
        }
        for city in &view.cities {
            // Node sites stand inside the economic radius and draw from a few tiles beyond.
            let reach = ((city.radius / 1000) as i32 + MARGIN_TILES + 3).clamp(0, SEARCH_TILES);
            for (dx, dy) in view
                .cat
                .spiral
                .iter()
                .take_while(|(dx, dy)| dx * dx + dy * dy <= reach * reach)
            {
                if !self.spend(1) {
                    return;
                }
                let at = view
                    .world
                    .offset(city.pos, i64::from(*dx) * 1000, i64::from(*dy) * 1000);
                if !view
                    .world
                    .terrain_at(at)
                    .is_some_and(|t| terrains.contains(&t))
                {
                    continue;
                }
                let (tx, ty) = (at.x.div_euclid(1000), at.y.div_euclid(1000));
                for my in -MARGIN_TILES..=MARGIN_TILES {
                    for mx in -MARGIN_TILES..=MARGIN_TILES {
                        self.margin.insert((at.body.0, at.face, tx + mx, ty + my));
                    }
                }
            }
        }
    }

    fn occupy(&mut self, et: &EntityType, pos: Pos) {
        let (x0, y0, w, h) = footprint(et, pos);
        for y in y0 - 1..=y0 + h {
            for x in x0 - 1..=x0 + w {
                let tile = (pos.body.0, pos.face, x, y);
                self.lanes.insert(tile);
                if x >= x0 && x < x0 + w && y >= y0 && y < y0 + h {
                    self.taken.insert(tile);
                }
            }
        }
    }

    /// Keeps a square of ground free of every building: where the army gathers.
    pub fn keep_clear(&mut self, at: Pos, tiles: i32) {
        let (cx, cy) = (at.x.div_euclid(1000), at.y.div_euclid(1000));
        for y in cy - tiles..=cy + tiles {
            for x in cx - tiles..=cx + tiles {
                let tile = (at.body.0, at.face, x, y);
                self.taken.insert(tile);
                self.lanes.insert(tile);
            }
        }
    }

    /// Keeps the footprint of a planned node gather site free of other buildings.
    pub fn reserve(&mut self, et: &EntityType, pos: Pos, hold: Hold) {
        let (x0, y0, w, h) = footprint(et, pos);
        for y in y0..y0 + h {
            for x in x0..x0 + w {
                let tile = (pos.body.0, pos.face, x, y);
                let hold = self
                    .reserved
                    .get(&tile)
                    .map_or(hold, |(_, held)| hold.max(*held));
                self.reserved.insert(tile, (et.id, hold));
            }
        }
    }

    /// Keeps the footprint of a planned site and the lane around it free of other buildings:
    /// a building beside the footprint would leave the site no lane.
    pub fn reserve_with_lane(&mut self, et: &EntityType, pos: Pos, hold: Hold) {
        self.kept.insert(et.id, pos);
        let (x0, y0, w, h) = footprint(et, pos);
        for y in y0 - 1..=y0 + h {
            for x in x0 - 1..=x0 + w {
                let tile = (pos.body.0, pos.face, x, y);
                let hold = self
                    .reserved
                    .get(&tile)
                    .map_or(hold, |(_, held)| hold.max(*held));
                self.reserved.insert(tile, (et.id, hold));
            }
        }
    }

    /// The spot kept with its lane for a site of `type_id`, if any.
    pub fn kept_spot(&self, type_id: DefId) -> Option<Pos> {
        self.kept.get(&type_id).copied()
    }

    /// Records a building this thought has ordered, so later choices keep clear of it.
    pub fn plan(&mut self, view: &View<'_>, type_id: DefId, pos: Pos) {
        self.occupy(&view.rules.entity_types[&type_id], pos);
        self.planned
            .push((view.cat.root_of(type_id), covering_city(view, pos)));
    }

    /// Asks the simulation whether a building may stand at `pos`, within the thought's
    /// preview budget.
    fn preview(&self, view: &View<'_>, subject: DefId, pos: Pos) -> Site {
        if self.previews.get() >= PREVIEWS {
            return Site::Later;
        }
        self.previews.set(self.previews.get() + 1);
        match view.world.check_placement(view.me, subject, pos) {
            // A site that cooperative building would make an ally's (task 192) is left alone:
            // a computer builds on its own land (task 195).
            Ok(pos) if view.world.construction_owner(view.me, subject, pos, 0) == view.me => {
                Site::At(pos)
            }
            _ => Site::Nowhere,
        }
    }

    /// Counts tile lookups; false once the thought's allowance is spent.
    fn spend(&self, lookups: usize) -> bool {
        self.lookups.set(self.lookups.get() + lookups);
        self.lookups.get() <= LOOKUPS
    }

    /// Known enemy strength in the cell of a position and the cells around it.
    pub fn danger(&self, pos: Pos) -> i64 {
        let (body, face, cx, cy) = cell_of(pos);
        (-1..=1)
            .flat_map(|dy| (-1..=1).map(move |dx| (dx, dy)))
            .filter_map(|(dx, dy)| self.threat.get(&(body, face, cx + dx, cy + dy)))
            .sum()
    }
}

/// The own complete city whose economic radius covers a position; nearest first.
fn covering_city(view: &View<'_>, pos: Pos) -> Option<EntityId> {
    view.cities
        .iter()
        .filter(|c| c.complete && c.pos.body == pos.body)
        .filter_map(|c| {
            let d = view.world.distance(c.pos, pos)?;
            (d <= c.radius.max(0) as u64).then_some((d, c.id))
        })
        .min()
        .map(|(_, id)| id)
}

/// What the placement rules of a type ask of the ground, read once per search.
struct Needs<'a> {
    et: &'a EntityType,
    /// A gather site whose slots come from node terrain: it may use ground reserved for its
    /// own type and the margins.
    node_site: bool,
    on_terrain: Vec<DefId>,
    adjacent: Vec<(DefId, i64)>,
    own_territory: bool,
    in_city: bool,
}

impl<'a> Needs<'a> {
    fn of(view: &View<'a>, subject: DefId) -> Option<Self> {
        let et = view.rules.entity_types.get(&subject)?;
        let rules = &et.placement_rules;
        Some(Self {
            et,
            node_site: et
                .gather_site
                .as_ref()
                .is_some_and(|s| s.slots_per_node > 0 && s.needs_node_terrain_id.is_some()),
            on_terrain: rules
                .iter()
                .filter(|r| r.rule == PlacementKind::OnTerrain)
                .filter_map(|r| r.ref_def_id)
                .collect(),
            adjacent: rules
                .iter()
                .filter(|r| r.rule == PlacementKind::AdjacentTerrain)
                .filter_map(|r| r.ref_def_id.map(|t| (t, r.distance)))
                .collect(),
            own_territory: rules
                .iter()
                .any(|r| r.rule == PlacementKind::InOwnTerritory),
            in_city: rules.iter().any(|r| r.rule == PlacementKind::InCityRadius),
        })
    }
}

/// How firmly a spot is kept for a site, from the loosest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Hold {
    /// The next site of a resource that has sites already.
    Next,
    /// The first site of a resource whose age has not come yet (an energy site: from the age
    /// before).
    Coming,
    /// The first site of a resource the player can build now: no other building takes it.
    First,
}

/// What ground kept for later a search leaves free, from the strictest to none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Keep {
    /// The ground near deposits with no site yet, and every spot kept for a node site.
    All,
    /// Every spot kept for a node site.
    Spots,
    /// The spots kept for first sites.
    Firsts,
    /// Only the spots of first sites the player can build now: a town with no other room
    /// builds there rather than not at all. Node sites never take another's spot.
    Nothing,
}

impl Keep {
    /// Whether a spot held so firmly stays closed to other buildings.
    fn keeps(self, hold: Hold) -> bool {
        match self {
            Keep::All | Keep::Spots => true,
            Keep::Firsts => hold >= Hold::Coming,
            Keep::Nothing => hold >= Hold::First,
        }
    }
}

/// The snapped centre for a building requested at `at`, if everything the player knows
/// allows it: explored buildable ground of the required terrain, own territory when the
/// type needs it, and no known building (or its lane) in the way.
fn fits(
    view: &View<'_>,
    ground: &Ground,
    needs: &Needs<'_>,
    at: Pos,
    lane: bool,
    territory: bool,
    keep: Keep,
) -> Option<Pos> {
    let et = needs.et;
    let pos = Pos {
        x: snap(at.x, et.footprint_w.max(1)),
        y: snap(at.y, et.footprint_h.max(1)),
        ..at
    };
    let (x0, y0, w, h) = footprint(et, pos);
    let obstacles = if lane { &ground.lanes } else { &ground.taken };
    for y in y0..y0 + h {
        for x in x0..x0 + w {
            ground.spend(1);
            let tile = (pos.body.0, pos.face, x, y);
            // Ground kept for another node site is not taken: a woodcutter's camp on the
            // spot kept beside the only rock left no room for a mine all match. A site may
            // always take the ground kept for its own type.
            let kept = ground.reserved.get(&tile).is_some_and(|(for_type, hold)| {
                *for_type != et.id && (needs.node_site || keep.keeps(*hold))
            });
            if obstacles.contains(&tile)
                || kept
                || (!needs.node_site && keep == Keep::All && ground.margin.contains(&tile))
            {
                return None;
            }
            if !view
                .world
                .is_explored_on_body(view.me, pos.body, pos.face, x, y)
            {
                return None;
            }
            let terrain = view.world.terrain_on_body(pos.body, pos.face, x, y)?;
            if !view
                .rules
                .terrains
                .get(&terrain)
                .is_some_and(|t| t.buildable)
                || needs.on_terrain.iter().any(|t| *t != terrain)
            {
                return None;
            }
            if territory
                && view.world.territory_owner_on_body(pos.body, pos.face, x, y) != Some(view.me)
            {
                return None;
            }
        }
    }
    for (terrain, distance) in &needs.adjacent {
        let reach = (distance / 1000).max(1) as i32;
        ground.spend(((w + 2 * reach) * (h + 2 * reach)) as usize);
        let near = (y0 - reach..y0 + h + reach).any(|y| {
            (x0 - reach..x0 + w + reach)
                .any(|x| view.world.terrain_on_body(pos.body, pos.face, x, y) == Some(*terrain))
        });
        if !near {
            return None;
        }
    }
    Some(pos)
}

/// Tiles of `terrain` whose centres lie within `radius` milli-tiles of `centre`.
fn count_terrain(view: &View<'_>, centre: Pos, terrain: DefId, radius: i64) -> i64 {
    let r = (radius / 1000) as i32;
    let limit = radius * radius;
    let mut count = 0;
    for dy in -r..=r {
        for dx in -r..=r {
            let (mx, my) = (i64::from(dx) * 1000, i64::from(dy) * 1000);
            if mx * mx + my * my > limit {
                continue;
            }
            let at = view.world.offset(centre, mx, my);
            if view.world.terrain_at(at) == Some(terrain) {
                count += 1;
            }
        }
    }
    count
}

/// The slots a gather site of `type_id` standing at `pos` will have, as the simulation counts
/// them from the node terrain around it.
pub(crate) fn site_slots(view: &View<'_>, type_id: DefId, pos: Pos) -> i64 {
    let Some(site) = view.rules.entity_types[&type_id].gather_site.as_ref() else {
        return 0;
    };
    let nodes = site.needs_node_terrain_id.map_or(0, |terrain| {
        count_terrain(view, pos, terrain, site.node_radius.max(0))
    });
    (site.slots_base + site.slots_per_node * nodes).min(site.slots_max)
}

/// Buildings of a line a city already holds, with those planned in this thought.
fn line_in_city(view: &View<'_>, ground: &Ground, root: DefId, city: EntityId) -> i64 {
    let standing = view
        .own
        .iter()
        .filter(|e| e.city_id == Some(city) && view.cat.root_of(e.type_id) == root)
        .count();
    let planned = ground
        .planned
        .iter()
        .filter(|(r, c)| *r == root && *c == Some(city))
        .count();
    (standing + planned) as i64
}

/// Tiles from a city centre within which a type may be placed.
fn search_radius(needs: &Needs<'_>, city: &City) -> i32 {
    let size = needs.et.footprint_w.max(needs.et.footprint_h).max(1);
    let radius = if needs.in_city {
        // All four corners of the footprint must lie inside the economic radius.
        city.radius - size * 710
    } else {
        city.border
    };
    ((radius / 1000) as i32).clamp(0, SEARCH_TILES)
}

/// A site for a building of type `subject` near one of the player's cities, or `None`.
///
/// Gather sites that take their slots from a node terrain go where the most of it is in
/// reach; everything else goes as near to a city centre as the ground allows. A free lane is
/// kept around other buildings when there is room.
pub(crate) fn find_site(view: &View<'_>, ground: &Ground, subject: DefId) -> Site {
    let Some(needs) = Needs::of(view, subject) else {
        return Site::Nowhere;
    };
    if view
        .world
        .placement_discovery_age(view.me, subject)
        .is_some()
    {
        return Site::Nowhere;
    }
    // The movie's options (task 248): soldiers' buildings and forts on the garrison ground,
    // towers beside the gates of the ring.
    if view.showcase.garrison_outside && crate::showcase::is_garrison(view, subject) {
        match garrison_site(view, ground, &needs, subject) {
            Site::Nowhere => {}
            found => return found,
        }
    }
    if view.showcase.city_walls && crate::showcase::is_tower(view, subject) {
        match tower_site(view, ground, &needs, subject) {
            Site::Nowhere => {}
            found => return found,
        }
    }
    let root = view.cat.root_of(subject);
    let node = needs
        .et
        .gather_site
        .as_ref()
        .filter(|s| s.slots_per_node > 0)
        .and_then(|s| s.needs_node_terrain_id.map(|t| (t, s)));
    // A search cut short by the lookup allowance is tried again later, not given up.
    let mut exhausted = false;
    // A lane of a tile is kept around every building so units and workers keep a way out.
    // Only a gather site drawn to node terrain, whose spot the deposit decides, may close
    // one when there is no other room.
    // The ground kept free near rock for a first mine is a preference too: a town hemmed in
    // by it builds there rather than not at all (a first age stalled for the whole match
    // with no room for a library or a farm).
    // The spot kept for a node site still to come goes last of all.
    let passes: &[(bool, Keep)] = if node.is_some() {
        &[(true, Keep::All), (false, Keep::All)]
    } else {
        &[
            (true, Keep::All),
            (true, Keep::Spots),
            (true, Keep::Firsts),
            (true, Keep::Nothing),
        ]
    };
    for &(lane, keep) in passes {
        for city in view.cities.iter().filter(|c| c.complete) {
            if needs.et.limit_scope == LimitScope::PerCity
                && line_in_city(view, ground, root, city.id) >= needs.et.limit_count
            {
                continue;
            }
            // The building counts for the nearest city that covers it, which near another
            // city is not always the one being searched around.
            let full = |pos: Pos| {
                needs.et.limit_scope == LimitScope::PerCity
                    && covering_city(view, pos).is_some_and(|c| {
                        c != city.id && line_in_city(view, ground, root, c) >= needs.et.limit_count
                    })
            };
            let reach = search_radius(&needs, city);
            let spots = view
                .cat
                .spiral
                .iter()
                .take_while(|(dx, dy)| dx * dx + dy * dy <= reach * reach)
                .map(|(dx, dy)| {
                    view.world
                        .offset(city.pos, i64::from(*dx) * 1000, i64::from(*dy) * 1000)
                });
            if let Some((terrain, site)) = node {
                if !lane {
                    // Searched together with the first pass.
                    continue;
                }
                let (mut ranked, cut) = node_candidates(
                    view,
                    ground,
                    &needs,
                    city,
                    (terrain, site),
                    (true, keep),
                    &full,
                );
                // A spot hard by another building is taken when it reaches clearly more of
                // the deposit: a town whose wood lay beside its centre otherwise put its
                // camp where it reached four trees of nine, and lived on that all match.
                let best = ranked.first().map_or(0, |(slots, _, _)| -slots);
                let (tight, cut_tight) = node_candidates(
                    view,
                    ground,
                    &needs,
                    city,
                    (terrain, site),
                    (false, keep),
                    &full,
                );
                exhausted |= cut || cut_tight;
                let mut tight: Vec<(i64, usize, Pos)> = tight
                    .into_iter()
                    .filter(|(slots, _, _)| -slots >= best + TIGHT_GAIN.max(best / 2))
                    .filter(|(_, _, pos)| !cuts_a_way(view, ground, needs.et, *pos))
                    .collect();
                tight.append(&mut ranked);
                for (_, _, pos) in tight {
                    match ground.preview(view, subject, pos) {
                        Site::Nowhere => {}
                        found => return found,
                    }
                }
            } else {
                for at in spots {
                    if !ground.spend(0) {
                        return Site::Later;
                    }
                    let Some(pos) = fits(view, ground, &needs, at, lane, needs.own_territory, keep)
                    else {
                        continue;
                    };
                    if full(pos) {
                        continue;
                    }
                    if !needs.in_city && ground.danger(pos) > 0 && lane {
                        continue;
                    }
                    match ground.preview(view, subject, pos) {
                        Site::Nowhere => {}
                        found => return found,
                    }
                }
            }
        }
    }
    if exhausted {
        Site::Later
    } else {
        Site::Nowhere
    }
}

/// Milli-tiles a tower stands inside the ring of walls, and either side of a gate.
const TOWER_INSET: i64 = 3500;
const TOWER_BESIDE: i64 = 4000;

/// A site on a city's garrison ground (task 248, `Brain::set_garrison_outside`): beyond the
/// farthest economic radius any own city can grow to, in the player's territory, the nearest
/// to the fort out there (or the first garrison building), else the nearest to the city; the
/// capital's ground first.
fn garrison_site(view: &View<'_>, ground: &Ground, needs: &Needs<'_>, subject: DefId) -> Site {
    use crate::showcase::{GARRISON_REACH, garrison_anchor, garrison_inner};
    let half = needs.et.footprint_w.max(needs.et.footprint_h).max(1) * 710;
    // Outside every own city's grown radius, not only the one searched round.
    let outside = |pos: Pos| {
        view.cities.iter().all(|c| {
            c.pos.body != pos.body
                || view.distance(c.pos, pos) as i64 + 1000 >= garrison_inner(view, c) + half
        })
    };
    for city in view.cities.iter().filter(|c| c.complete) {
        let inner = garrison_inner(view, city) + half;
        let outer = city.border + GARRISON_REACH - half;
        if inner > outer {
            continue;
        }
        let anchor = garrison_anchor(view, city).and_then(|a| view.world.vector(city.pos, a));
        let r = (outer / 1000) as i32;
        let mut spots: Vec<(i64, i32, i32)> = Vec::new();
        for dy in -r..=r {
            for dx in -r..=r {
                let (mx, my) = (i64::from(dx) * 1000, i64::from(dy) * 1000);
                let d2 = mx * mx + my * my;
                if d2 < inner * inner || d2 > outer * outer {
                    continue;
                }
                let key = anchor.map_or(d2, |(ax, ay)| (mx - ax).pow(2) + (my - ay).pow(2));
                spots.push((key, dy, dx));
            }
        }
        spots.sort_unstable();
        for (_, dy, dx) in spots {
            if !ground.spend(0) {
                return Site::Later;
            }
            let at = view
                .world
                .offset(city.pos, i64::from(dx) * 1000, i64::from(dy) * 1000);
            let Some(pos) = fits(view, ground, needs, at, true, true, Keep::All) else {
                continue;
            };
            if !outside(pos) || ground.danger(pos) > 0 {
                continue;
            }
            match ground.preview(view, subject, pos) {
                Site::Nowhere => {}
                found => return found,
            }
        }
    }
    Site::Nowhere
}

/// A site for a tower beside a gate of the capital's ring of walls (task 248,
/// `Brain::set_city_walls`): inside the ring, either side of each gate in turn.
fn tower_site(view: &View<'_>, ground: &Ground, needs: &Needs<'_>, subject: DefId) -> Site {
    let Some(city) = crate::showcase::capital(view) else {
        return Site::Nowhere;
    };
    for k in crate::fortify::ring_gates(view, city) {
        let (middle, (sx, sy)) = crate::fortify::ring_side(view, city, k, TOWER_INSET);
        for side in [1, -1] {
            let at = view.world.offset(
                middle,
                side * sx * TOWER_BESIDE / 1000,
                side * sy * TOWER_BESIDE / 1000,
            );
            let Some(pos) = fits(
                view,
                ground,
                needs,
                at,
                true,
                needs.own_territory,
                Keep::All,
            ) else {
                continue;
            };
            match ground.preview(view, subject, pos) {
                Site::Nowhere => {}
                found => return found,
            }
        }
    }
    Site::Nowhere
}

/// A site exactly at `at`, where a lost building of the line stood (task 152): the ground must
/// still be free of what the player knows (no lane is asked for: a building stood there), the
/// city covering it must have room for the line, and the simulation must allow it.
pub(crate) fn at_spot(view: &View<'_>, ground: &Ground, subject: DefId, at: Pos) -> Site {
    let Some(needs) = Needs::of(view, subject) else {
        return Site::Nowhere;
    };
    let Some(pos) = fits(
        view,
        ground,
        &needs,
        at,
        false,
        needs.own_territory,
        Keep::Nothing,
    ) else {
        return Site::Nowhere;
    };
    let root = view.cat.root_of(subject);
    if needs.et.limit_scope == LimitScope::PerCity
        && covering_city(view, pos)
            .is_some_and(|c| line_in_city(view, ground, root, c) >= needs.et.limit_count)
    {
        return Site::Nowhere;
    }
    ground.preview(view, subject, pos)
}

/// Whether a building at `pos` would cut a way through: the free tiles around its footprint
/// (no building, ground the workers can walk) form more than one stretch, and more than one
/// of the regions they lead to is more than a small pocket, without those regions meeting
/// round the building within a few tiles. A camp hard by the town centre and the shore
/// would shut the workers in.
fn cuts_a_way(view: &View<'_>, ground: &Ground, et: &EntityType, pos: Pos) -> bool {
    let rules = view.rules;
    let classes: BTreeSet<u32> = rules
        .entity_types
        .values()
        .filter(|t| !t.harvester.is_empty() && rules.is_available(t.id, view.faction))
        .filter_map(|t| t.movement.as_ref().map(|m| m.movement_class_id))
        .collect();
    let (x0, y0, w, h) = footprint(et, pos);
    let inside = |x: i32, y: i32| x >= x0 && x < x0 + w && y >= y0 && y < y0 + h;
    let free = |x: i32, y: i32| {
        !inside(x, y)
            && !ground.taken.contains(&(pos.body.0, pos.face, x, y))
            && view
                .world
                .terrain_on_body(pos.body, pos.face, x, y)
                .is_some_and(|terrain| {
                    classes.iter().any(|class| {
                        rules
                            .movement_class_terrain
                            .get(class)
                            .is_some_and(|rows| rows.iter().any(|r| r.terrain_id == terrain))
                    })
                })
    };
    // The ring of tiles around the footprint, in order round it.
    let (left, right, top, bottom) = (x0 - 1, x0 + w, y0 - 1, y0 + h);
    let mut ring: Vec<(i32, i32)> = Vec::new();
    ring.extend((left..right).map(|x| (x, top)));
    ring.extend((top..bottom).map(|y| (right, y)));
    ring.extend((left + 1..=right).rev().map(|x| (x, bottom)));
    ring.extend((top + 1..=bottom).rev().map(|y| (left, y)));
    ground.spend(ring.len());
    let open: Vec<bool> = ring.iter().map(|(x, y)| free(*x, *y)).collect();
    let starts = (0..open.len())
        .filter(|i| open[*i] && !open[(i + open.len() - 1) % open.len()])
        .count();
    if starts <= 1 {
        return false;
    }
    // Several stretches: do they still meet round the building, close by? Ground they
    // reach only as a small closed pocket (between the building, rock and water, with no
    // other building beside it) does not count: nothing is cut off there.
    let targets: Vec<(i32, i32)> = ring
        .iter()
        .zip(&open)
        .filter(|(_, o)| **o)
        .map(|(t, _)| *t)
        .collect();
    let (bx0, bx1, by0, by1) = (
        left - CUT_REACH,
        right + CUT_REACH,
        top - CUT_REACH,
        bottom + CUT_REACH,
    );
    let mut seen: BTreeSet<(i32, i32)> = BTreeSet::new();
    let mut open_sides = 0;
    for start in &targets {
        if seen.contains(start) {
            continue;
        }
        let mut queue = std::collections::VecDeque::from([*start]);
        seen.insert(*start);
        let (mut size, mut wide) = (0, false);
        while let Some((x, y)) = queue.pop_front() {
            size += 1;
            for (nx, ny) in [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)] {
                if nx < bx0 || nx > bx1 || ny < by0 || ny > by1 {
                    wide = true;
                    continue;
                }
                // A pocket beside another building is that building's way out.
                if !inside(nx, ny) && ground.taken.contains(&(pos.body.0, pos.face, nx, ny)) {
                    wide = true;
                }
                if !seen.contains(&(nx, ny)) && free(nx, ny) {
                    seen.insert((nx, ny));
                    queue.push_back((nx, ny));
                }
            }
        }
        if wide || size >= POCKET_TILES {
            open_sides += 1;
        }
    }
    ground.spend(seen.len());
    open_sides > 1
}

/// Free ground a building may close off without cutting a way: a pocket this small.
const POCKET_TILES: usize = 40;

/// Tiles beyond a building's ring within which its free neighbours must still meet.
const CUT_REACH: i32 = 10;

/// Spots for a gather site drawn from node terrain around one city, the most node tiles
/// in reach first, then the nearest to the city: (minus slots, spiral order, centre). The
/// node tiles around the city are found once; only spots near one are tried.
/// The flag is set when the lookup allowance ran out before the search was done.
fn node_candidates(
    view: &View<'_>,
    ground: &Ground,
    needs: &Needs<'_>,
    city: &City,
    (terrain, site): (DefId, &rom_rules::GatherSite),
    (lane, keep): (bool, Keep),
    full: &dyn Fn(Pos) -> bool,
) -> (Vec<(i64, usize, Pos)>, bool) {
    let reach = search_radius(needs, city);
    let radius = site.node_radius.max(0);
    let scan = reach + (radius / 1000) as i32 + 3;
    let node_tiles: Vec<Pos> = view
        .cat
        .spiral
        .iter()
        .take_while(|(dx, dy)| dx * dx + dy * dy <= scan * scan)
        .map(|(dx, dy)| {
            view.world
                .offset(city.pos, i64::from(*dx) * 1000, i64::from(*dy) * 1000)
        })
        .filter(|at| view.world.terrain_at(*at) == Some(terrain))
        .collect();
    ground.spend((scan * scan * 3) as usize);
    let mut ranked: Vec<(i64, usize, Pos)> = Vec::new();
    if node_tiles.is_empty() {
        return (ranked, !ground.spend(0));
    }
    let mut exhausted = false;
    let spots = view
        .cat
        .spiral
        .iter()
        .take_while(|(dx, dy)| dx * dx + dy * dy <= reach * reach)
        .map(|(dx, dy)| {
            view.world
                .offset(city.pos, i64::from(*dx) * 1000, i64::from(*dy) * 1000)
        });
    for (order, at) in spots.enumerate() {
        if !ground.spend(0) {
            exhausted = true;
            break;
        }
        let near = node_tiles
            .iter()
            .any(|n| view.distance(at, *n) <= radius as u64 + 3000);
        if !near {
            continue;
        }
        let Some(pos) = fits(view, ground, needs, at, lane, needs.own_territory, keep) else {
            continue;
        };
        if full(pos) {
            continue;
        }
        let nodes = count_terrain(view, pos, terrain, radius);
        ground.spend(120);
        let slots = (site.slots_base + site.slots_per_node * nodes).min(site.slots_max);
        if slots > 0 {
            ranked.push((-slots, order, pos));
        }
        if slots >= site.slots_max {
            // Nothing farther out can be better.
            break;
        }
    }
    ranked.sort_unstable_by_key(|(worth, order, _)| (*worth, *order));
    (ranked, exhausted)
}

/// The spot the next gather site of a node-terrain type would take, and the slots it would
/// have, judged only by what the player knows (no placement preview, no discovery check):
/// the spot kept free for a site that is still to come.
pub(crate) fn node_spot(view: &View<'_>, ground: &Ground, subject: DefId) -> Option<(Pos, i64)> {
    let needs = Needs::of(view, subject)?;
    let site = needs
        .et
        .gather_site
        .as_ref()
        .filter(|s| s.slots_per_node > 0)?;
    let terrain = site.needs_node_terrain_id?;
    for pass in [(true, Keep::All), (false, Keep::All)] {
        for city in view.cities.iter().filter(|c| c.complete) {
            let (found, _) =
                node_candidates(view, ground, &needs, city, (terrain, site), pass, &|_| {
                    false
                });
            if let Some((slots, _, pos)) = found.first() {
                return Some((*pos, -slots));
            }
        }
    }
    None
}

/// A spot for a building that draws on no node terrain (an energy site, task 209) near one of
/// the player's cities, to keep free until it is built: the farthest from the centre that
/// leaves a lane around it, inside the type's reach of the city, so the ground near the centre
/// stays for the buildings that want it. Only what the player knows is checked; the simulation
/// is not asked. The search has its own allowance of lookups (`SPOT_LOOKUPS`) and leaves the
/// thought's untouched.
pub(crate) fn free_spot(view: &View<'_>, ground: &Ground, subject: DefId) -> Option<Pos> {
    let start = ground.lookups.get();
    let found = spot_farthest_out(view, ground, subject, start);
    ground.lookups.set(start);
    found
}

/// The search of `free_spot`, cities in order, the strict pass first, from the edge of each
/// city's reach inwards; gives up past `SPOT_LOOKUPS` lookups from `start`.
fn spot_farthest_out(
    view: &View<'_>,
    ground: &Ground,
    subject: DefId,
    start: usize,
) -> Option<Pos> {
    let needs = Needs::of(view, subject)?;
    for keep in [Keep::All, Keep::Spots] {
        for city in view.cities.iter().filter(|c| c.complete) {
            let reach = search_radius(&needs, city);
            let spots: Vec<(i32, i32)> = view
                .cat
                .spiral
                .iter()
                .copied()
                .take_while(|(dx, dy)| dx * dx + dy * dy <= reach * reach)
                .collect();
            for (dx, dy) in spots.into_iter().rev() {
                if ground.lookups.get() - start > SPOT_LOOKUPS {
                    return None;
                }
                let at = view
                    .world
                    .offset(city.pos, i64::from(dx) * 1000, i64::from(dy) * 1000);
                if let Some(pos) = fits(view, ground, &needs, at, true, needs.own_territory, keep) {
                    return Some(pos);
                }
            }
        }
    }
    None
}

/// A site for an automated colony (task 219): ground of its own first, where its governor has
/// room for the sites its type keeps beside the towns' own. Spots are tried out to the edge of
/// the borders and a colony's area beyond, around every own town and colony, nearest first; a
/// spot must stand clear of every own town's and colony's area by half a colony's reach (and
/// the city spacing), fit with a lane, be no other player's land and be out of known danger.
/// The first whose area (`colony_room`) has room for every site the colony keeps is asked of
/// the simulation, failing that the roomiest spot with half of it. Where no such ground is
/// left, a city's place among the towns will do (`find_city_site`). The searches have
/// allowances of lookups and previews of their own and leave the thought's as they were: the
/// colony comes after a crowded town's other buildings, whose failed searches spent them.
///
/// With a wider city spacing (`View::wide_spacing`), the whole search is made at that spacing
/// first and again at the rules' own only where it found nothing, and not even then when the
/// spacing is strict (task 241).
pub(crate) fn find_colony_site(view: &View<'_>, ground: &Ground, colony_type: DefId) -> Site {
    if let Some(wide) = view.wide_spacing() {
        match colony_site_at(view, ground, colony_type, Some(wide)) {
            Site::Nowhere if !view.city_spacing_strict => {}
            found => return found,
        }
    }
    colony_site_at(view, ground, colony_type, None)
}

/// `find_colony_site` at the rules' spacing (`wide` `None`) or a wider one.
fn colony_site_at(view: &View<'_>, ground: &Ground, colony_type: DefId, wide: Option<i64>) -> Site {
    let (lookups, previews) = (ground.lookups.get(), ground.previews.get());
    ground.lookups.set(0);
    ground.previews.set(0);
    let mut site = colony_site(view, ground, colony_type, wide);
    if site == Site::Nowhere {
        ground.lookups.set(0);
        ground.previews.set(0);
        site = city_site(view, ground, colony_type, &BTreeSet::new(), wide);
    }
    ground.lookups.set(lookups);
    ground.previews.set(previews);
    site
}

/// The search of `find_colony_site`, within `COLONY_LOOKUPS` lookups and `PREVIEWS` previews.
fn colony_site(view: &View<'_>, ground: &Ground, colony_type: DefId, wide: Option<i64>) -> Site {
    let rules = view.rules;
    let Some(needs) = Needs::of(view, colony_type) else {
        return Site::Nowhere;
    };
    let Some(colony) = needs.et.colony.as_ref() else {
        return Site::Nowhere;
    };
    let reach = needs
        .et
        .territory
        .as_ref()
        .map_or(0, |t| t.economic_radius.max(0));
    // Room its sites take with a lane each, counted on a lattice of every second tile.
    let need: i64 = colony
        .sites
        .iter()
        .filter_map(|s| {
            let et = rules.entity_types.get(&s.site_type_id)?;
            Some(s.cap.max(0) * (et.footprint_w.max(1) + 1) * (et.footprint_h.max(1) + 1) / 4)
        })
        .sum();
    let spacing = wide.unwrap_or_else(|| rules.constant("city.spacing").unwrap_or(0).max(0));
    let others = wide.map(|_| known_cities(view));
    let free = rules
        .ages
        .get(&view.age)
        .is_some_and(|a| a.free_colonisation);
    // Every own town and colony, finished or not, with its area.
    let towns: Vec<(Pos, i64, i64, bool)> = view
        .world
        .cities(view.me)
        .into_iter()
        .filter_map(|id| view.world.entity(id))
        .map(|e| {
            let border = rules.entity_types[&e.type_id]
                .territory
                .as_ref()
                .map_or(0, |t| t.border_radius);
            (
                e.pos,
                view.world.city_economic_radius(e.id),
                border,
                crate::view::operational(e),
            )
        })
        .collect();
    // A colony's own ground lies beyond every town's area by half its own reach at least, and
    // the city spacing.
    let clear = |pos: Pos| {
        towns.iter().all(|(town, radius, ..)| {
            town.body != pos.body
                || view.distance(*town, pos) >= spacing.max(radius + reach / 2) as u64
        }) && others
            .as_ref()
            .is_none_or(|cities| clear_of(view, cities, pos, spacing))
    };
    let mut candidates: Vec<(i32, usize, Pos)> = Vec::new();
    for (i, (centre, _, border, complete)) in towns.iter().enumerate() {
        if !complete {
            continue;
        }
        let far = ((border + reach) / 1000) as i32;
        for dy in (-far..=far).step_by(COLONY_STEP as usize) {
            for dx in (-far..=far).step_by(COLONY_STEP as usize) {
                let d2 = dx * dx + dy * dy;
                if d2 > far * far {
                    continue;
                }
                let at = view
                    .world
                    .offset(*centre, i64::from(dx) * 1000, i64::from(dy) * 1000);
                if clear(at) {
                    candidates.push((d2, i, at));
                }
            }
        }
    }
    // Nearest to a town first; ties in the towns' order, then by place.
    candidates.sort_unstable_by_key(|(d2, i, at)| (*d2, *i, at.body.0, at.face, at.y, at.x));
    let mut seen = BTreeSet::new();
    let mut best: Option<(i64, Pos)> = None;
    let mut weighed = 0;
    for (_, _, at) in candidates {
        if ground.lookups.get() > COLONY_LOOKUPS || weighed >= COLONY_WEIGHED {
            break;
        }
        let Some(pos) = fits(
            view,
            ground,
            &needs,
            at,
            true,
            needs.own_territory && !free,
            Keep::All,
        ) else {
            continue;
        };
        if !seen.insert((pos.body.0, pos.face, pos.x, pos.y))
            || view
                .world
                .territory_owner_on_body(
                    pos.body,
                    pos.face,
                    pos.x.div_euclid(1000),
                    pos.y.div_euclid(1000),
                )
                .is_some_and(|owner| owner != view.me)
            || !clear(pos)
            || ground.danger(pos) > 0
        {
            continue;
        }
        weighed += 1;
        let room = colony_room(view, ground, &towns, pos, reach);
        if room >= need {
            match ground.preview(view, colony_type, pos) {
                Site::Nowhere => continue,
                found => return found,
            }
        }
        if room * 2 >= need && best.is_none_or(|(most, _)| room > most) {
            best = Some((room, pos));
        }
    }
    match best {
        Some((_, pos)) => ground.preview(view, colony_type, pos),
        None => Site::Nowhere,
    }
}

/// Free ground in a colony's area at `pos` (`reach` milli-tiles round it), counted on a lattice
/// of every second tile: explored, buildable, no known building on it, no other player's land
/// and no other own town's or colony's area.
fn colony_room(
    view: &View<'_>,
    ground: &Ground,
    towns: &[(Pos, i64, i64, bool)],
    pos: Pos,
    reach: i64,
) -> i64 {
    let r = (reach / 1000) as i32;
    let mut room = 0;
    for dy in (-r..=r).step_by(2) {
        for dx in (-r..=r).step_by(2) {
            if dx * dx + dy * dy > r * r {
                continue;
            }
            ground.spend(1);
            let at = view
                .world
                .offset(pos, i64::from(dx) * 1000, i64::from(dy) * 1000);
            let (x, y) = (at.x.div_euclid(1000), at.y.div_euclid(1000));
            let free = !ground.taken.contains(&(at.body.0, at.face, x, y))
                && view
                    .world
                    .is_explored_on_body(view.me, at.body, at.face, x, y)
                && view
                    .world
                    .terrain_at(at)
                    .and_then(|t| view.rules.terrains.get(&t))
                    .is_some_and(|t| t.buildable)
                && view
                    .world
                    .territory_owner_on_body(at.body, at.face, x, y)
                    .is_none_or(|owner| owner == view.me)
                && !towns.iter().any(|(town, radius, ..)| {
                    town.body == at.body && view.distance(*town, at) <= (*radius).max(0) as u64
                });
            if free {
                room += 1;
            }
        }
    }
    room
}

/// A site for another city: inside the player's borders (or anywhere not foreign once
/// the age allows free colonisation), at least the city spacing from every own city, and
/// with the most resources and open ground around it.
///
/// With a wider city spacing (`View::wide_spacing`, task 241) the site is looked for on a
/// ring from that spacing to `WIDE_RING_TILES` beyond it round each city, at least that far
/// from every city the player knows of (its own, founded or ordered, and others' on explored
/// ground); where none is found, the search is made again at the rules' spacing, unless the
/// spacing is strict (`View::city_spacing_strict`): then there is no site.
pub(crate) fn find_city_site(
    view: &View<'_>,
    ground: &Ground,
    city_type: DefId,
    starved: &BTreeSet<DefId>,
) -> Site {
    if let Some(wide) = view.wide_spacing() {
        let (lookups, previews) = (ground.lookups.get(), ground.previews.get());
        match city_site(view, ground, city_type, starved, Some(wide)) {
            Site::Nowhere if !view.city_spacing_strict => {
                ground.lookups.set(lookups);
                ground.previews.set(previews);
            }
            found => return found,
        }
    }
    city_site(view, ground, city_type, starved, None)
}

/// Cities the player knows of, for a wider city spacing: its own, standing or as sites, and
/// those its builders are ordered to found, and other players' on ground it has explored.
fn known_cities(view: &View<'_>) -> Vec<Pos> {
    let world = view.world;
    let is_city = |t: DefId| {
        view.rules
            .entity_types
            .get(&t)
            .and_then(|et| et.territory.as_ref())
            .is_some_and(|t| t.is_city)
    };
    let mut cities: Vec<Pos> = world
        .players()
        .flat_map(|p| world.cities(p.id))
        .filter_map(|id| world.entity(id))
        .filter(|e| {
            e.owner == view.me
                || world.is_explored_on_body(
                    view.me,
                    e.pos.body,
                    e.pos.face,
                    e.pos.x.div_euclid(1000),
                    e.pos.y.div_euclid(1000),
                )
        })
        .map(|e| e.pos)
        .collect();
    cities.extend(view.own.iter().flat_map(|e| {
        e.orders()
            .iter()
            .filter(|o| o.kind.as_str() == "construct" && o.subject.is_some_and(is_city))
            .filter_map(|o| o.target_pos)
    }));
    cities
}

/// Whether `pos` stands at least `spacing` from every one of `cities` on its body.
fn clear_of(view: &View<'_>, cities: &[Pos], pos: Pos, spacing: i64) -> bool {
    cities
        .iter()
        .all(|c| c.body != pos.body || view.distance(*c, pos) >= spacing.max(0) as u64)
}

/// Tile offsets from `near` (exclusive) to `near + WIDE_RING_TILES` tiles round a centre, on
/// a lattice of every third tile, nearest first.
fn wide_ring(near: i32) -> Vec<(i32, i32)> {
    let far = near + WIDE_RING_TILES;
    let mut ring: Vec<(i32, i32)> = (-far..=far)
        .flat_map(|dy| (-far..=far).map(move |dx| (dx, dy)))
        .filter(|(dx, dy)| {
            let d2 = dx * dx + dy * dy;
            d2 > near * near && d2 <= far * far && dx.rem_euclid(3) == 0 && dy.rem_euclid(3) == 0
        })
        .collect();
    ring.sort_by_key(|(dx, dy)| (dx * dx + dy * dy, *dy, *dx));
    ring
}

/// `find_city_site` at the rules' spacing (`wide` `None`) or a wider one.
fn city_site(
    view: &View<'_>,
    ground: &Ground,
    city_type: DefId,
    starved: &BTreeSet<DefId>,
    wide: Option<i64>,
) -> Site {
    let Some(needs) = Needs::of(view, city_type) else {
        return Site::Nowhere;
    };
    let spacing = wide.unwrap_or_else(|| view.rules.constant("city.spacing").unwrap_or(0));
    let others = wide.map(|_| known_cities(view));
    let ring = wide.map(|w| wide_ring((w / 1000) as i32));
    let free = view
        .rules
        .ages
        .get(&view.age)
        .is_some_and(|a| a.free_colonisation);
    let node_terrains: Vec<DefId> = view
        .cat
        .node_terrains
        .iter()
        .copied()
        .filter(|t| view.world.knows_terrain(view.me, *t))
        .collect();
    // Node terrain of a resource the player has no gather site for (rock with no mine yet),
    // or whose sites are full with no room for another: a town without metal (or with forty
    // timber a period) for the whole match stays in its age, so a new city goes there.
    let mut wanted: BTreeSet<DefId> = view
        .cat
        .gather_sites
        .values()
        .filter(|sites| sites.iter().all(|s| view.line_count(*s) == 0))
        .flatten()
        .filter(|s| view.rules.is_available(**s, view.faction))
        .filter_map(|s| view.rules.entity_types[s].gather_site.as_ref())
        .filter(|g| g.slots_per_node > 0)
        .filter_map(|g| g.needs_node_terrain_id)
        .filter(|t| node_terrains.contains(t))
        .collect();
    wanted.extend(starved.iter().filter(|t| node_terrains.contains(t)));
    let mut ranked: Vec<(i64, usize, Pos)> = Vec::new();
    let mut order = 0;
    for city in view.cities.iter().filter(|c| c.complete) {
        let near = (spacing / 1000) as i32;
        // At a wider spacing the ring beyond it is searched whatever the base border: the
        // placement rules say whether the ground is the player's.
        let reach = match wide {
            None => ((city.border / 1000) as i32).clamp(0, SEARCH_TILES),
            Some(_) => near + WIDE_RING_TILES,
        };
        for (dx, dy) in ring.as_deref().unwrap_or(&view.cat.spiral) {
            let d2 = dx * dx + dy * dy;
            if d2 > reach * reach || !ground.spend(0) {
                break;
            }
            // Cities stand a spacing apart; a lattice of every third tile is fine enough.
            if d2 <= near * near || dx.rem_euclid(3) != 0 || dy.rem_euclid(3) != 0 {
                continue;
            }
            let at = view
                .world
                .offset(city.pos, i64::from(*dx) * 1000, i64::from(*dy) * 1000);
            // At a wider spacing a spot too near a known city is passed over before its ground
            // is looked at (a footprint snaps by less than a tile): around a grown realm most
            // of the ring is, and looking at it spent the thought's allowance.
            if others
                .as_ref()
                .is_some_and(|cities| !clear_of(view, cities, at, spacing - SNAP_SLACK))
            {
                continue;
            }
            let Some(pos) = fits(
                view,
                ground,
                &needs,
                at,
                true,
                needs.own_territory && !free,
                Keep::All,
            ) else {
                continue;
            };
            if view.cities.iter().any(|c| {
                c.pos.body == pos.body && view.distance(c.pos, pos) < spacing.max(0) as u64
            }) || others
                .as_ref()
                .is_some_and(|cities| !clear_of(view, cities, pos, spacing))
                || ground.danger(pos) > 0
            {
                continue;
            }
            order += 1;
            ranked.push((0, order, pos));
        }
    }
    // Value the surroundings of a thinned-out set of candidates only.
    let step = (ranked.len() / 24).max(1);
    let mut valued: Vec<(i64, usize, Pos)> = ranked
        .into_iter()
        .step_by(step)
        .map(|(_, order, pos)| {
            let mut value = 0;
            for dy in (-CITY_VALUE_TILES..=CITY_VALUE_TILES).step_by(2) {
                for dx in (-CITY_VALUE_TILES..=CITY_VALUE_TILES).step_by(2) {
                    let at = view
                        .world
                        .offset(pos, i64::from(dx) * 1000, i64::from(dy) * 1000);
                    let Some(terrain) = view.world.terrain_at(at) else {
                        continue;
                    };
                    if wanted.contains(&terrain) {
                        value += 12;
                    } else if node_terrains.contains(&terrain) {
                        value += 3;
                    } else if needs.on_terrain.contains(&terrain) {
                        value += 1;
                    }
                }
            }
            (-value, order, pos)
        })
        .collect();
    valued.sort_unstable_by_key(|(value, order, _)| (*value, *order));
    for (_, _, pos) in valued {
        match ground.preview(view, city_type, pos) {
            Site::Nowhere => {}
            found => return found,
        }
    }
    Site::Nowhere
}
