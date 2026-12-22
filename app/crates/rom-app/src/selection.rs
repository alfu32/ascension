// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The simulation thread's side of interaction: the selection, control groups, the command
//! palette and build placement. It turns pick events from the render thread into commands for
//! player one, and describes the result as plain data for the HUD snapshot.
//!
//! Behaviour comes from components and production rows, never from definition keys.

use std::collections::{BTreeMap, BTreeSet};

use rom_render::{
    ButtonState, HudButton, HudCard, HudCityRadius, HudMarker, HudPalette, HudPlacement, HudQueue,
    HudQueueItem, HudRegionKind, HudSelection, HudSnapshot, HudTile, MarkerKind, Modifiers,
    PaletteTab, PickEvent, PointerButton, SurfacePos, slot_of_key,
};
use rom_rules::{DefId, EntityClass, EntityType, ProductionMode, Rules, StanceFamily};
use rom_sim::{BodyId, Command, Entity, EntityId, PlayerId, Pos, SimError, Topology, World};

use crate::palette_icons::generic_icon as icon_of;
use crate::space_view::SpaceFrame;

/// The person's player in a standalone match (player one); a network match gives the person
/// the player of their seat instead ([`Controller::for_player`]).
pub const PLAYER: PlayerId = PlayerId(1);
/// Ticks an order marker stays visible: half a second.
const MARKER_TICKS: u64 = 10;
/// Ticks within which a second press of a group digit centres the camera.
/// The fewest milli-tiles between two dabs of one stroke: one tile, so a small brush does not
/// stack orders on a tile (task 150).
const STROKE_MIN_SPACING: i64 = 1000;
/// Paint orders a stroke may give per game second (20 ticks), whatever the mouse does: a long
/// stroke cannot flood the order queue or a network session (task 150).
pub const STROKE_ORDERS_PER_SECOND: u32 = 60;
/// Paint orders one pointer event may give: a fast drag across the screen is spread over the
/// next events instead of one burst (task 150).
const STROKE_ORDERS_PER_EVENT: usize = 16;
/// The ticks in one game second.
const STROKE_WINDOW_TICKS: u64 = 20;
/// The slot of the Build tab's "Generate at random" button (task 258): the last of the grid (B),
/// beside the brushes of every page.
const REGENERATE_SLOT: usize = 14;

/// A brush stroke in progress (task 150).
#[derive(Clone, Debug)]
struct BrushStroke {
    /// Where the last dab went: the next ones are laid from here.
    last: Pos,
    /// The tiles already painted by this stroke: a tile is dabbed once per stroke.
    tiles: BTreeSet<(BodyId, u8, i32, i32)>,
    /// The game second the order budget counts in, as its first tick.
    window: u64,
    /// Orders given in that second.
    given: u32,
}

/// The dab positions from `from` (already painted) to `to`, `spacing` milli-tiles apart along
/// the straight line on the surface, the last one no farther than `to`. Across a face edge or
/// onto another body the line is not followed: only `to` itself is returned.
fn stroke_samples(from: Pos, to: Pos, spacing: i64) -> Vec<Pos> {
    if from.face != to.face || from.body != to.body {
        return vec![to];
    }
    let (dx, dy) = (
        i64::from(to.x) - i64::from(from.x),
        i64::from(to.y) - i64::from(from.y),
    );
    let length = (dx * dx + dy * dy).isqrt();
    let spacing = spacing.max(1);
    (1..=length / spacing)
        .map(|i| Pos {
            x: (i64::from(from.x) + dx * i * spacing / length) as i32,
            y: (i64::from(from.y) + dy * i * spacing / length) as i32,
            ..from
        })
        .collect()
}

const GROUP_DOUBLE_TICKS: u64 = 10;
/// Fewest ticks between two placement checks.
const PLACEMENT_CHECK_TICKS: u64 = 3;
/// Ticks a message stays in the event line: five seconds.
const MESSAGE_TICKS: u64 = 100;
/// Ticks helpers wait for a site they were sent to build (standalone: it appears next tick).
const HELPER_TRIES: u8 = 6;
/// The same in a network match, where the site appears a round trip later.
const NETWORK_HELPER_TRIES: u8 = 200;
/// Ticks a research ordered in a network match shows as started before its order comes back
/// (standalone it is in the world the next tick).
const NETWORK_PENDING_TICKS: u64 = 40;
/// Units trained by a Shift click.
const SHIFT_BATCH: usize = 5;
/// Where the Delete button sits on the Order tab: the last slot (B), or the first free one of
/// `DELETE_SLOTS` when a market's trades fill it.
const DELETE_SLOT: usize = 14;
const DELETE_SLOTS: [usize; 3] = [14, 4, 9];
/// Where Attack ground sits on the Order tab (G).
const GROUND_SLOT: usize = 9;
/// Where "Make capital" (task 221) stands on a city's Order tab: the first free of these.
const CAPITAL_SLOTS: [usize; 3] = [10, 11, 12];
/// Where Jump sits on the Order tab (S), or the first free slot after it (task 169).
const JUMP_SLOTS: [usize; 4] = [6, 5, 4, 2];
/// Where Drop sits on the Order tab (F), or the first free slot after it (task 169).
const DROP_SLOTS: [usize; 4] = [8, 5, 2, 3];
/// Where Call up sits on the Order tab (F), or the first free slot after it (task 141).
const CALL_UP_SLOTS: [usize; 4] = [8, 4, 6, 2];
/// Where Stand down sits on the Order tab (R), or the first free slot after it.
const STAND_DOWN_SLOTS: [usize; 4] = [3, 4, 6, 2];
/// The character the window sends for the Delete key (task 142).
pub const DELETE_KEY: char = '\u{7f}';
/// Combat stance behaviours offered as buttons, in this order.
const STANCE_BEHAVIORS: [&str; 4] = ["aggressive", "defensive", "stand_ground", "hold_fire"];

/// A named palette page and its (slot, product) entries.
type PageRows = (String, Vec<(usize, DefId)>);

/// Sorted rows packed into pages of fifteen from slot 0: the first page is named `first`, the
/// next ones `{more} 2`, `{more} 3` and so on.
fn pack(rows: &[&rom_rules::Production], first: &str, more: &str) -> Vec<PageRows> {
    rows.chunks(15)
        .enumerate()
        .map(|(n, chunk)| {
            (
                if n == 0 {
                    first.to_owned()
                } else {
                    format!("{more} {}", n + 1)
                },
                chunk
                    .iter()
                    .enumerate()
                    .map(|(slot, row)| (slot, row.product_def_id))
                    .collect(),
            )
        })
        .collect()
}

/// Whether a technology is a cell of the research grid: a track level or an age advance.
fn is_grid_tech(rules: &Rules, def: DefId) -> bool {
    rules.techs.get(&def).is_some_and(|t| {
        matches!(
            t.kind,
            rom_rules::TechKind::Track | rom_rules::TechKind::Age
        )
    })
}

/// The research page holding the next age advance of a player in `age`: the page a Library
/// opens on. The last page when every age advance is done or none is on a page.
fn library_default_page(rules: &Rules, age: DefId, pages: &[PageRows]) -> usize {
    let Some(current) = rules.ages.get(&age).map(|a| a.ordinal) else {
        return 0;
    };
    let advances_to_next = |def: DefId| {
        rules
            .techs
            .get(&def)
            .is_some_and(|t| t.kind == rom_rules::TechKind::Age)
            && rules.tech_effects.get(&def).into_iter().flatten().any(|e| {
                e.effect == rom_rules::TechEffectKind::SetAge
                    && e.target_def_id
                        .and_then(|id| rules.ages.get(&id))
                        .is_some_and(|a| a.ordinal == current + 1)
            })
    };
    let grid_pages = pages
        .iter()
        .filter(|(_, entries)| entries.iter().any(|(_, d)| is_grid_tech(rules, *d)))
        .count();
    pages
        .iter()
        .position(|(_, entries)| entries.iter().any(|(_, d)| advances_to_next(*d)))
        .unwrap_or(grid_pages.saturating_sub(1))
}

/// What a palette button does when pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Construct(DefId),
    Train(DefId),
    Research(DefId),
    Stop,
    AttackMove,
    Stance(DefId),
    Orbit,
    Travel,
    /// Every worker inside the selected gather buildings leaves.
    Release,
    /// The selected carriers set their passengers down around themselves once landed; a carrier
    /// in orbit launches its craft.
    Unload,
    /// The selected landed ships return to orbit.
    Lift,
    /// The selected ships in orbit come straight down onto the ground below them.
    Land,
    /// The next point clicked is patrolled: walked to and from, or in orbit circled.
    Patrol,
    /// The next city clicked becomes the selected traders' route partner.
    TradeRoute,
    /// The governors of the selected automated colonies pause, or resume when all are paused.
    Governor,
    /// The selected market buys one lot of a resource (task 107).
    Buy(DefId),
    /// The selected market sells one lot of a resource (task 107).
    Sell(DefId),
    /// The next point clicked is fired at by the selected units' projectile weapons (task 142).
    AttackGround,
    /// The next point clicked is where the selected jumpers jump (task 169).
    Jump,
    /// The next point clicked on the planet below is where the selected ships in orbit drop
    /// their infantry (task 169).
    Drop,
    /// The selected own units and buildings leave; a finished building asks first (task 142).
    Delete,
    /// The answer to "Delete?": yes.
    DeleteYes,
    /// The answer to "Delete?": no.
    DeleteNo,
    /// The selected workers are called up as militia (task 141).
    CallUp,
    /// The selected militia stand down into workers again (task 141).
    StandDown,
    /// An ascended player picks open land of a habitable planet to descend onto (task 76).
    Descend,
    /// An ascended player picks a moon or asteroid to bring to life (task 77).
    BringLife,
    /// The brush an ascended player paints the planet it brought to life with (task 77).
    Brush(DefId),
    /// The planet shown, which the ascended player may paint, is replaced by a new random world
    /// (task 258).
    Regenerate,
    /// An ascended player of the good picks a free orbit to create a planet body on (task 233).
    CreateBody,
    /// An ascended player of the good picks a point of the star map to create a star at (task
    /// 233).
    CreateStar,
    /// An ascended player of the good places a stellarator (task 235).
    PlaceStellarator,
    /// The inspected stellarator dials the address typed on its dial pad (task 235).
    DialTyped,
    /// The inspected stellarator dials an address of the address book (task 235).
    Redial(rom_sim::StellaratorAddress),
    /// Types a symbol (0-9, then A-Z) into the dial pad (task 235).
    DialSymbol(usize),
    /// Erases the last symbol typed into the dial pad (task 235).
    DialErase,
    /// The inspected stellarator closes the link it dials (task 235).
    CloseLink,
    /// An ascended player of the evil picks a city of another player to destroy (task 234).
    DestroyCity,
    /// An ascended player of the evil picks a planet or a resource body to destroy (task 234).
    DestroyPlanet,
    /// An ascended player of the evil picks a star system to destroy (task 234).
    DestroyStar,
    /// The formation of the selection's group orders, and the selection forms up (task 143).
    Formation(DefId),
    /// The selected own city becomes the capital after the move's wait (task 221).
    MakeCapital(EntityId),
}

/// What the camera shows, as far as turning picks into orders needs it.
#[derive(Clone, Copy, Debug, Default)]
pub struct ViewCtx {
    /// The body of the planet shown (body 0 in a world of one surface).
    pub planet: BodyId,
    /// The system the camera is anchored to.
    pub system: Option<u32>,
    /// Whether the camera is at the system or star-map level, where picks are in space.
    pub in_space: bool,
    /// The plane of that system.
    pub frame: Option<SpaceFrame>,
}

#[derive(Clone, Debug)]
struct Placement {
    def: DefId,
    footprint: (i64, i64),
    /// A piece of a fortification or field line: on a diagonal it reserves the square of its
    /// longer side, any other building the square its turned corners reach (task 179).
    line_piece: bool,
    centre: Option<Pos>,
    valid: Option<bool>,
    dirty: bool,
    checked: Option<u64>,
    checked_age: Option<DefId>,
    /// The turn R and Ctrl with the wheel give it, degrees in steps of 45 (task 165); it stays
    /// for the next placement of the same type until the tool is disarmed.
    facing: u16,
    /// A gate pointed at an own wall snaps onto it: the wall's facing there (task 165).
    wall: Option<u16>,
    /// Where the pointer last was, to aim again after a turn.
    pointer: Option<Pos>,
    /// The building in the air this ghost lands (task 170); `None` for a construction.
    landing: Option<EntityId>,
    /// A stellarator an ascended player of the good places by its power (task 235).
    power: bool,
}

impl Placement {
    /// A building armed for placement, unturned.
    fn new(def: DefId, et: &EntityType) -> Self {
        Self {
            def,
            footprint: (et.footprint_w, et.footprint_h),
            line_piece: rom_sim::is_line_piece(et),
            centre: None,
            valid: None,
            dirty: false,
            checked: None,
            checked_age: None,
            facing: 0,
            wall: None,
            pointer: None,
            landing: None,
            power: false,
        }
    }

    /// The landing ghost of building `id` of type `et` in the air, turned as it flies (task
    /// 170).
    fn landing(id: EntityId, et: &EntityType, facing: u16) -> Self {
        Self {
            facing: rom_sim::snap_facing(facing),
            landing: Some(id),
            ..Self::new(et.id, et)
        }
    }

    /// The ghost of a stellarator an ascended player of the good places (task 235).
    fn power(et: &EntityType) -> Self {
        Self {
            power: true,
            ..Self::new(et.id, et)
        }
    }

    /// Whether a builder has to build it: neither a landing nor a power's placement.
    fn built(&self) -> bool {
        self.landing.is_none() && !self.power
    }

    /// The facing the ghost shows and the order carries: along the wall it snapped onto, else
    /// the player's turn.
    fn shown_facing(&self) -> u16 {
        self.wall.unwrap_or(self.facing)
    }
}

#[derive(Clone, Copy, Debug)]
struct Marker {
    pos: Pos,
    kind: MarkerKind,
    tick: u64,
}

/// Other builders that join a construction once its site exists.
#[derive(Clone, Debug)]
struct Helpers {
    pos: Pos,
    def: DefId,
    builders: Vec<EntityId>,
    tries: u8,
}

/// Commands held back until the tick after a `stop` has been applied.
#[derive(Clone, Debug)]
struct Requeue {
    after_tick: u64,
    commands: Vec<Command>,
}

/// Presentation-only memory: the simulation keeps route direction and terminal orders private.
#[derive(Debug)]
struct RouteView {
    home: EntityId,
    target: EntityId,
    order: Option<rom_sim::OrderId>,
    to_target: bool,
}

/// The one way the person's orders reach the world (rule 3). Standalone, they are submitted to
/// the leader's world at once (the match core journals what it accepts); in a network match
/// the world is the follower's and read only, and orders and camera visits wait in the
/// [`Outbox`] for the server, which applies them at its next tick and sends them back in the
/// journal. Reading the world goes through `Deref`; nothing else can change it.
#[derive(Debug)]
pub enum OrderSink<'a> {
    /// A standalone match: the leader's world.
    Lead(&'a mut World),
    /// A network match: the follower's world and the orders for the server.
    Follow {
        /// The follower's world.
        world: &'a World,
        /// What goes to the server.
        outbox: &'a mut Outbox,
    },
}

/// Orders and camera visits for the server, in the order they were given.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outbox {
    /// Orders, each sent as a `ClientMessage::Order`.
    pub orders: Vec<Command>,
    /// Planets the camera visits, each sent as a `ClientMessage::Visit`.
    pub visits: Vec<BodyId>,
}

impl std::ops::Deref for OrderSink<'_> {
    type Target = World;

    fn deref(&self) -> &World {
        match self {
            Self::Lead(world) => world,
            Self::Follow { world, .. } => world,
        }
    }
}

impl OrderSink<'_> {
    /// Gives an order. Standalone the world accepts or refuses it now; in a network match it
    /// is sent, and a refusal comes back from the server later (`Rejected`).
    pub fn submit(&mut self, command: Command) -> Result<(), SimError> {
        match self {
            Self::Lead(world) => world.submit(command).map(|_| ()),
            Self::Follow { outbox, .. } => {
                outbox.orders.push(command);
                Ok(())
            }
        }
    }
}

/// Selection, groups, palette state and placement of the person's player.
#[derive(Debug, Default)]
pub struct Controller {
    selection: Vec<EntityId>,
    hovered: Option<EntityId>,
    /// Targets of orders given by a right click lately, whether hostile, and the tick: their
    /// rings flash (task 151).
    flashes: Vec<(EntityId, bool, u64)>,
    blocked_notices: BTreeSet<rom_sim::OrderId>,
    routes: BTreeMap<EntityId, RouteView>,
    foreign: Option<EntityId>,
    groups: [Vec<EntityId>; 10],
    last_group: Option<(usize, u64)>,
    tab: PaletteTab,
    /// The palette page the player turned to; `None` shows the default page of the tab.
    page: Option<usize>,
    data_tab: usize,
    pending_research: BTreeMap<DefId, u64>,
    attack_move: bool,
    /// The next right-click (or click) on the ground orders a patrol there.
    patrol: bool,
    /// Whether the patrol pick already gave a point (Shift held): later points queue behind it.
    patrol_started: bool,
    /// The next city clicked becomes the selected traders' route partner (task 72).
    trade_pick: bool,
    /// The next click on the ground is fired at by the selected units (task 142).
    ground_pick: bool,
    /// The next click on the ground is where the selected jumpers jump (task 169).
    jump_pick: bool,
    /// The next click on the planet below is where the selected ships drop their troops
    /// (task 169).
    drop_pick: bool,
    /// A delete waiting for its "yes": the entities it takes and the slot of its button.
    delete_confirm: Option<(Vec<EntityId>, usize)>,
    /// The person chose the Order tab for this selection: it stays open even when deleting is
    /// all it offers.
    order_chosen: bool,
    /// The next click on the ground (or an own airfield) is where the selected aircraft land
    /// (task 123).
    land_pick: bool,
    /// The next click on a planet's ground is where the ascended player descends (task 76).
    descend_pick: bool,
    /// The next right click on a moon or asteroid brings it to life (task 77).
    life_pick: bool,
    /// The next right click on a system's plane creates a planet body there (task 233).
    body_pick: bool,
    /// The next right click on the star map creates a star there (task 233).
    star_pick: bool,
    /// The power of the evil in hand (task 234): the next right click on a city, a body or a
    /// star system destroys it.
    ruin_pick: Option<Action>,
    /// Clicks on the ground of the planet shown paint with this brush (task 77).
    brush: Option<DefId>,
    /// The brush stroke under way: the left button is held on the ground (task 150).
    stroke: Option<BrushStroke>,
    placement: Option<Placement>,
    /// The fortification line or minefield being dragged (task 147b).
    line: Option<lines::LineDrag>,
    markers: Vec<Marker>,
    helpers: Vec<Helpers>,
    requeue: Vec<Requeue>,
    message: Option<(String, u64)>,
    /// Ticks the event line's message stays: [`MESSAGE_TICKS`], or an alert's marker life.
    message_life: u64,
    /// The entity the event line's message is about: clicking the line flies there.
    message_about: Option<EntityId>,
    focus: Option<Pos>,
    ordered: bool,
    view: ViewCtx,
    /// The composed models, for the palette's pictures (task 91); generic pictograms without.
    models: Option<std::sync::Arc<crate::looks::ModelBook>>,
    /// The person's player: the seat's in a network match.
    me: Me,
    /// Ticks the helpers of a construction wait for its site to appear.
    helper_tries: u8,
    /// Ticks a research just ordered shows as started while its order is on its way.
    pending_ticks: u64,
    /// What the person's orders did, for the sound (task 125): taken after each pick.
    cues: Vec<crate::sound::UiCue>,
    /// The formation picked for group orders (task 143); Square until one is.
    formation: Option<DefId>,
    /// The unit under direct control (task 200), if any.
    direct: crate::direct::DirectControl,
    /// The address typed into a stellarator's dial pad (task 235).
    dial_pad: crate::stellarator_view::DialPad,
}

/// The person's player, player one unless the session says otherwise.
#[derive(Clone, Copy, Debug)]
struct Me(PlayerId);

impl Default for Me {
    fn default() -> Self {
        Self(PLAYER)
    }
}

/// Distance in milli-tiles between two positions; positions beyond reach (or on faces that do
/// not touch) rank last.
fn distance(world: &World, a: Pos, b: Pos) -> u64 {
    world.distance(a, b).unwrap_or(u64::MAX)
}

/// Whether an entity stands in the space of a system (on a star's plane).
/// An entity on a surface, in a system's space or between systems: a ship in transit stays
/// selectable for its whole journey.
fn present(world: &World, id: EntityId) -> Option<&Entity> {
    world.entity(id).or_else(|| {
        world
            .transits()
            .find(|t| t.entity.id == id)
            .map(|t| &t.entity)
    })
}

/// Whether `entity` is an orbital craft in a planet's air that can climb to its orbit.
fn climbs(world: &World, entity: &Entity) -> bool {
    world.is_craft_type(entity.type_id)
        && world.orbit(entity.id).is_none()
        && entity.container_id.is_none()
        && !in_space(world, entity)
}

/// Whether `entity` is an own building that can lift off now (task 170).
fn lifts_building(world: &World, entity: &Entity) -> bool {
    world.check_lift_off(entity.id).is_ok()
}

/// Whether `entity` is an aircraft on or near the ground that can take off (task 123).
fn takes_off(world: &World, entity: &Entity) -> bool {
    world.is_aircraft_type(entity.type_id) && world.is_grounded(entity.id)
}

/// Whether `entity` is an aircraft that is not standing on the ground (task 123).
fn can_land_aircraft(world: &World, entity: &Entity) -> bool {
    world.is_aircraft_type(entity.type_id)
        && entity.container_id.is_none()
        && !world.is_aircraft_landed(entity.id)
}

/// Whether units of this type go with an army (task 140): unarmed movers that heal or keep
/// supply and are not civilians (medics, supply carts, repair drones; not priests).
fn supports_army(rules: &Rules, et: &EntityType) -> bool {
    et.class == EntityClass::Unit
        && et.movement.is_some()
        && et.weapons.is_empty()
        && (et.healer.is_some() || et.supply.is_some())
        && !rules
            .tags
            .values()
            .any(|t| t.key == "civilian" && rules.has_tag(et.id, t.id))
}

/// Whether units of this type belong in a military selection (task 140): armed units that
/// are not workers (builders, harvesters, traders), and the units that support them.
fn of_the_army(rules: &Rules, et: &EntityType) -> bool {
    let worker = et.builder.is_some() || !et.harvester.is_empty() || et.trader.is_some();
    et.class == EntityClass::Unit && !worker && (!et.weapons.is_empty() || supports_army(rules, et))
}

/// Whether units of this type run trade routes (caravans, space freighters).
fn runs_routes(world: &World, type_id: DefId) -> bool {
    world.rules().entity_types[&type_id]
        .trader
        .as_ref()
        .is_some_and(|t| t.runs_routes)
}

/// Whether the entity is a finished city of a player (not a neutral one).
fn is_city(world: &World, entity: &Entity) -> bool {
    entity.owner != PlayerId(0)
        && entity.build_progress.is_none()
        && world.rules().entity_types[&entity.type_id]
            .territory
            .as_ref()
            .is_some_and(|t| t.is_city)
}

/// Whether the entity orbits a planet and can come down onto it (a carrier, a freighter or an
/// orbital craft; never a satellite).
fn lands(world: &World, entity: &Entity) -> bool {
    world.orbit(entity.id).is_some()
        && !world.is_orbit_bound(entity.type_id)
        && (world.can_land_type(entity.type_id) || world.is_craft_type(entity.type_id))
}

/// Height of a ship in orbit above the ground, in tiles, as the world view draws it.
const ORBIT_LIFT_MILLI: u32 = 8000;

fn in_space(world: &World, entity: &Entity) -> bool {
    world
        .body(entity.pos.body)
        .is_some_and(|b| b.kind == rom_rules::BodyKind::Star)
}

/// Reconstructs the arrival check from public city footprints; route direction is private.
fn reached_city(world: &World, unit: Pos, city: &Entity) -> bool {
    // A freighter between planets (or in their orbit) is on another body than its city.
    if unit.body != city.pos.body {
        return false;
    }
    let et = &world.rules().entity_types[&city.type_id];
    let pos = |p: Pos| SurfacePos {
        face: p.face,
        x: i64::from(p.x),
        y: i64::from(p.y),
    };
    let delta = match world.surface(city.pos.body).map(|s| s.topology()) {
        Some(Topology::Cube(surface)) => surface.unfold(pos(city.pos), pos(unit)),
        Some(Topology::Flat { .. }) => Some((
            i64::from(unit.x) - i64::from(city.pos.x),
            i64::from(unit.y) - i64::from(city.pos.y),
        )),
        None => None,
    };
    let Some((x, y)) = delta else { return false };
    let dx = (x.abs() - et.footprint_w * 500).max(0);
    let dy = (y.abs() - et.footprint_h * 500).max(0);
    let reach = world.rules().constant("build.reach").unwrap_or(0);
    i128::from(dx) * i128::from(dx) + i128::from(dy) * i128::from(dy)
        <= i128::from(reach) * i128::from(reach)
}

fn snap(coordinate: i32, size: i64) -> i32 {
    ((i64::from(coordinate) - size * 500 + 500).div_euclid(1000) * 1000 + size * 500) as i32
}

/// A blocked production order's reason in player-facing words.
fn blocked_reason(reason: &str) -> String {
    match reason {
        "pop_cap" => "Population limit reached",
        "no_spawn_tile" => "No free ground or water beside it",
        "space_age" => "Needs the space age",
        "launch_site" | "no_spawn_space" => "No room to launch",
        other => other,
    }
    .to_owned()
}

fn rules_class(world: &World, entity: &Entity) -> EntityClass {
    world.rules().entity_types[&entity.type_id].class
}

/// The icon of a brush (task 77): a deposit shows the resource it yields (by the gather site that
/// needs or stands on its terrain, or its node's), other brushes their family's picture.
fn brush_icon(rules: &Rules, brush: DefId) -> String {
    let Some(row) = rules.brushes.get(&brush) else {
        return "icons/brush_land".into();
    };
    let resource = row
        .node_type_id
        .and_then(|n| {
            rules
                .entity_types
                .get(&n)?
                .node
                .as_ref()
                .map(|n| n.resource_id)
        })
        .or_else(|| {
            let terrain = row.terrain_id?;
            rules
                .entity_types
                .values()
                .filter_map(|et| et.gather_site.as_ref())
                .find(|g| g.needs_node_terrain_id == Some(terrain))
                .map(|g| g.resource_id)
        })
        .or_else(|| {
            // A deposit a gather site stands on (oil under its well).
            let terrain = row
                .terrain_id
                .filter(|_| row.family == rom_rules::BrushFamily::Deposit)?;
            rules.entity_types.values().find_map(|et| {
                et.placement_rules
                    .iter()
                    .any(|p| {
                        p.rule == rom_rules::PlacementKind::OnTerrain
                            && p.ref_def_id == Some(terrain)
                    })
                    .then_some(et.gather_site.as_ref()?.resource_id)
            })
        });
    match (row.family, resource) {
        (rom_rules::BrushFamily::Deposit | rom_rules::BrushFamily::Biome, Some(resource)) => {
            let key = rules.key(resource);
            format!("icons/res_{}", key.split_once('.').map_or(key, |(_, k)| k))
        }
        (family, _) => family_icon(family).into(),
    }
}

/// The picture of a brush family (task 114).
fn family_icon(family: rom_rules::BrushFamily) -> &'static str {
    match family {
        rom_rules::BrushFamily::Land => "icons/brush_land",
        rom_rules::BrushFamily::Water => "icons/brush_water",
        rom_rules::BrushFamily::Elevation => "icons/brush_elevation",
        rom_rules::BrushFamily::Biome => "icons/brush_biome",
        rom_rules::BrushFamily::Deposit => "icons/brush_deposit",
    }
}

/// The name of a brush family as the palette lists it, and as the hint line says it.
fn family_names(family: rom_rules::BrushFamily) -> (&'static str, &'static str) {
    match family {
        rom_rules::BrushFamily::Land => ("Land", "land"),
        rom_rules::BrushFamily::Water => ("Water", "water"),
        rom_rules::BrushFamily::Elevation => ("Elevation", "mountains"),
        rom_rules::BrushFamily::Biome => ("Biomes", "biomes"),
        rom_rules::BrushFamily::Deposit => ("Deposits", "deposits"),
    }
}

/// A brush's size among the brushes that paint the same thing (family, terrain, node and
/// height), by radius: 1 small, 2 wide, 3 huge (task 114).
fn brush_size(rules: &Rules, brush: DefId) -> u8 {
    let Some(row) = rules.brushes.get(&brush) else {
        return 1;
    };
    let paints = |b: &rom_rules::LifeBrush| {
        (
            b.family,
            b.terrain_id,
            b.node_type_id,
            b.height_op,
            b.height,
        )
    };
    let smaller = rules
        .brushes
        .values()
        .filter(|b| paints(b) == paints(row) && b.radius < row.radius)
        .count();
    (smaller + 1).min(3) as u8
}

/// The mark of a brush's button: the colour of the terrain it lays and its size (task 114).
fn brush_mark(rules: &Rules, brush: DefId) -> rom_render::IconMark {
    rom_render::IconMark::Brush {
        swatch: rules
            .brushes
            .get(&brush)
            .and_then(|b| b.terrain_id)
            .and_then(|t| crate::terrain::terrain_swatch(rules, t)),
        size: brush_size(rules, brush),
    }
}

/// A brush's rollover name: its own, its size and how many tiles across it paints.
fn brush_label(rules: &Rules, brush: DefId) -> String {
    let size = ["small", "wide", "huge"][usize::from(brush_size(rules, brush).clamp(1, 3) - 1)];
    let across = rules
        .brushes
        .get(&brush)
        .map_or(1, |b| (2 * b.radius / 1000).max(1));
    format!(
        "{} \u{b7} {size} brush, {across} tile{} across",
        rules.def(brush).name,
        if across == 1 { "" } else { "s" }
    )
}

fn stance_icon(behavior: &str) -> &'static str {
    match behavior {
        "aggressive" => "icons/cmd_attack",
        "defensive" => "icons/cmd_guard",
        "stand_ground" => "icons/cmd_hold",
        _ => "icons/cmd_cancel",
    }
}

/// Whether `player` may place a building of type `def` centred near `centre`, turned to
/// `facing` (task 165). Delegates to the simulation's own check, so the preview always agrees
/// with `construct` at submit.
pub fn placement_check(
    world: &World,
    player: PlayerId,
    def: DefId,
    centre: Pos,
    facing: u16,
) -> Result<(), SimError> {
    world
        .check_placement_facing(player, def, centre, facing)
        .map(|_| ())
}

/// The check behind a ghost: a construction's placement, or where a building in the air would
/// land (task 170).
fn ghost_check(
    world: &World,
    player: PlayerId,
    p: &Placement,
    centre: Pos,
    facing: u16,
) -> Result<(), SimError> {
    match p.landing {
        Some(building) => world.check_touch_down(building, centre, facing).map(|_| ()),
        None if p.power => world.stellarator_site(player, centre, facing).map(|_| ()),
        None => placement_check(world, player, p.def, centre, facing),
    }
}

impl Controller {
    /// An empty controller for the standalone player.
    #[cfg(test)]
    pub fn new() -> Self {
        Self::for_player(PLAYER)
    }

    /// An empty controller for `player`, the person's player in this session.
    pub fn for_player(player: PlayerId) -> Self {
        Self {
            me: Me(player),
            helper_tries: HELPER_TRIES,
            ..Self::default()
        }
    }

    /// The person's player.
    pub fn me(&self) -> PlayerId {
        self.me.0
    }

    /// In a network match a construction site appears only after the server's turn comes
    /// back: its helpers wait that long, and a research ordered shows as started until then.
    pub fn set_network(&mut self) {
        self.helper_tries = NETWORK_HELPER_TRIES;
        self.pending_ticks = NETWORK_PENDING_TICKS;
    }

    /// Whether `def` was just ordered researched and its order is not in the world yet.
    fn research_pending(&self, world: &World, def: DefId) -> bool {
        self.pending_research
            .get(&def)
            .is_some_and(|at| world.tick().saturating_sub(*at) <= self.pending_ticks)
    }

    /// Gives the controller the composed models, so palette buttons show their pictures.
    pub fn set_models(&mut self, models: std::sync::Arc<crate::looks::ModelBook>) {
        self.models = Some(models);
    }

    /// Tells the controller what the camera shows, so picks become positions on the right body.
    pub fn set_view(&mut self, view: ViewCtx) {
        self.view = view;
    }

    /// The simulation position of a picked surface position: milli-tiles on a face of the planet
    /// shown, or, in space, orbit-radius units times 1000 from the star of the system shown.
    fn pos_of(&self, surface: SurfacePos) -> Pos {
        if self.view.in_space
            && let Some(frame) = self.view.frame
        {
            return frame.pos_of(surface.x as f32 / 1000.0, surface.y as f32 / 1000.0);
        }
        let clamp = |v: i64| v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
        Pos {
            x: clamp(surface.x),
            y: clamp(surface.y),
            face: surface.face,
            body: self.view.planet,
        }
    }

    /// Puts a line in the event line.
    pub fn notify(&mut self, world: &World, text: impl Into<String>) {
        self.say(world, text);
    }

    /// Puts a line about an entity in the event line; clicking the line flies the camera to it.
    pub fn notify_about(&mut self, world: &World, text: impl Into<String>, about: EntityId) {
        self.say(world, text);
        self.message_about = Some(about);
    }

    /// Puts an alert in the event line for `life` ticks (at least the usual five seconds);
    /// clicking the line flies the camera to what it is about (task 118).
    pub fn notify_alert(
        &mut self,
        world: &World,
        text: impl Into<String>,
        about: Option<EntityId>,
        life: u64,
    ) {
        self.say(world, text);
        self.message_about = about;
        self.message_life = life.max(MESSAGE_TICKS);
    }

    /// Player one's finished buildings that train units and are not cities.
    pub fn select_producers(&mut self, world: &World) {
        let me = self.me();
        let rules = world.rules();
        let ids: Vec<EntityId> = world
            .entities()
            .filter(|e| e.owner == me && e.build_progress.is_none())
            .filter(|e| {
                let et = &rules.entity_types[&e.type_id];
                et.class == EntityClass::Building
                    && et.territory.as_ref().is_none_or(|t| !t.is_city)
                    && rules
                        .production
                        .get(&e.type_id)
                        .into_iter()
                        .flatten()
                        .any(|r| r.mode == ProductionMode::Train)
            })
            .map(|e| e.id)
            .collect();
        self.set_selection(ids);
    }

    /// Finished producers offering track research, in entity id order.
    pub fn select_researchers(&mut self, world: &World) {
        let me = self.me();
        let rules = world.rules();
        self.set_selection(
            world
                .entities()
                .filter(|e| e.owner == me && e.build_progress.is_none())
                .filter(|e| {
                    rules
                        .production
                        .get(&e.type_id)
                        .into_iter()
                        .flatten()
                        .any(|r| {
                            r.mode == ProductionMode::Research
                                && rules
                                    .techs
                                    .get(&r.product_def_id)
                                    .is_some_and(|t| t.kind == rom_rules::TechKind::Track)
                        })
                })
                .map(|e| e.id)
                .collect(),
        );
    }

    /// Player one's ships (movers standing in a system's space), ascending.
    pub fn select_own_ships(&mut self, world: &World) {
        let me = self.me();
        let ships: Vec<EntityId> = world
            .entities()
            .filter(|e| e.owner == me && e.container_id.is_none() && in_space(world, e))
            .filter(|e| world.rules().entity_types[&e.type_id].movement.is_some())
            .map(|e| e.id)
            .collect();
        self.set_selection(ships);
    }

    /// Selects every orbital craft of player one that is not aboard a carrier.
    pub fn select_own_craft(&mut self, world: &World) {
        let me = self.me();
        let craft: Vec<EntityId> = world
            .entities()
            .filter(|e| e.owner == me && e.container_id.is_none())
            .filter(|e| world.is_craft_type(e.type_id))
            .map(|e| e.id)
            .collect();
        self.set_selection(craft);
    }

    /// Every entity in one of the person's control groups (task 193: the assistant leaves them
    /// alone).
    #[cfg(feature = "assist")]
    pub fn grouped(&self) -> BTreeSet<EntityId> {
        self.groups.iter().flatten().copied().collect()
    }

    /// True once the player has issued any order; the demo then leaves player one alone.
    pub fn player_has_ordered(&self) -> bool {
        self.ordered
    }

    /// A camera focus request made since the last call.
    pub fn take_focus_pos(&mut self) -> Option<Pos> {
        self.focus.take()
    }

    /// The focus request in tiles of its face.
    #[cfg(test)]
    pub fn take_focus(&mut self) -> Option<(f32, f32)> {
        self.focus
            .take()
            .map(|p| (p.x as f32 / 1000.0, p.y as f32 / 1000.0))
    }

    /// Selected entity ids, ascending.
    pub fn selection(&self) -> &[EntityId] {
        &self.selection
    }

    /// What the orders given since the last call did, for the sound (task 125).
    pub fn take_cues(&mut self) -> Vec<crate::sound::UiCue> {
        std::mem::take(&mut self.cues)
    }

    // ----- helpers -------------------------------------------------------------------------

    fn say(&mut self, world: &World, text: impl Into<String>) {
        self.message = Some((text.into(), world.tick()));
        self.message_about = None;
        self.message_life = MESSAGE_TICKS;
    }

    fn mine<'w>(&self, world: &'w World, id: EntityId) -> Option<&'w Entity> {
        let me = self.me();
        present(world, id).filter(|e| e.owner == me)
    }

    fn own_selected<'w>(&self, world: &'w World) -> Vec<&'w Entity> {
        self.selection
            .iter()
            .filter_map(|id| self.mine(world, *id))
            .collect()
    }

    fn is_enemy(world: &World, me: PlayerId, entity: &Entity) -> bool {
        let team_of = |id: PlayerId| world.players().find(|p| p.id == id).map(|p| p.team);
        entity.owner != me && entity.owner != PlayerId(0) && team_of(entity.owner) != team_of(me)
    }

    /// Selects `id` alone (task 253: the avatar at the end of the journey).
    pub fn select_only(&mut self, id: EntityId) {
        self.set_selection(vec![id]);
    }

    /// Selects `ids` (task 257: the ships the inhibitor notice sends to attack it).
    pub fn select_these(&mut self, ids: Vec<EntityId>) {
        self.set_selection(ids);
    }

    fn set_selection(&mut self, mut ids: Vec<EntityId>) {
        ids.sort();
        ids.dedup();
        if ids != self.selection {
            self.delete_confirm = None;
            self.order_chosen = false;
        }
        self.selection = ids;
        self.foreign = None;
        self.page = None;
    }

    #[allow(clippy::too_many_arguments)]
    fn submit(
        &mut self,
        world: &mut OrderSink<'_>,
        executor: EntityId,
        kind: &str,
        subject: Option<DefId>,
        target_entity: Option<EntityId>,
        target_pos: Option<Pos>,
        queue: bool,
    ) -> bool {
        let me = self.me();
        let command = Command {
            player: me,
            executor,
            kind: kind.into(),
            subject,
            target_entity,
            target_pos,
            queue,
            text: None,
            facing: None,
        };
        self.send(world, command)
    }

    /// Submits `command`, saying why when it is refused.
    fn send(&mut self, world: &mut OrderSink<'_>, command: Command) -> bool {
        let (executor, subject) = (command.executor, command.subject);
        let kind = command.kind.clone();
        match world.submit(command) {
            Ok(_) => {
                if kind == "research"
                    && let Some(def) = subject
                {
                    self.pending_research.insert(def, world.tick());
                }
                self.ordered = true;
                self.cues
                    .push(crate::sound::UiCue::Ordered { executor, kind });
                true
            }
            Err(error) => {
                self.say(world, rejection_message(world, self.me(), &error, subject));
                self.cues.push(crate::sound::UiCue::Refused);
                false
            }
        }
    }

    // ----- events --------------------------------------------------------------------------

    /// Applies one pick event in a standalone world (tests).
    #[cfg(test)]
    pub fn handle(&mut self, world: &mut World, event: PickEvent) {
        self.handle_with(&mut OrderSink::Lead(world), event);
    }

    /// Applies one pick event; the orders it gives go into `world`, the order sink.
    pub fn handle_with(&mut self, world: &mut OrderSink<'_>, event: PickEvent) {
        // Direct control (task 200): the session takes the steering, H and Escape hand the unit
        // back, and nothing else reaches the selection meanwhile.
        if self.direct.unit().is_some() {
            match event {
                PickEvent::Steer(steer) => self.direct.steer(*steer),
                PickEvent::Hotkey { ch, .. }
                    if ch.eq_ignore_ascii_case(&crate::direct::CONTROL_KEY) =>
                {
                    self.leave_control(world)
                }
                PickEvent::Escape => self.leave_control(world),
                PickEvent::Pointed { entity } => self.hovered = entity.map(EntityId),
                PickEvent::HoverExit => self.hovered = None,
                _ => {}
            }
            return;
        }
        // A stellarator's dial pad shown, the keyboard types the address (task 235): 0-9 and A-Z,
        // Delete erases.
        if let PickEvent::Hotkey { ch, modifiers } = &event
            && !modifiers.ctrl
            && !modifiers.alt
            && let Some(ring) = self.dialing_ring(world)
        {
            if *ch == DELETE_KEY {
                self.dial_pad.erase(ring);
                return;
            }
            if self.dial_pad.push(ring, *ch) {
                return;
            }
        }
        match event {
            PickEvent::Steer(_) => {}
            PickEvent::Hotkey { ch, modifiers }
                if ch.eq_ignore_ascii_case(&crate::direct::CONTROL_KEY)
                    && !modifiers.ctrl
                    && !modifiers.alt =>
            {
                self.take_control(world);
            }
            PickEvent::HudClick {
                region: HudRegionKind::TakeControl,
                ..
            } => self.take_control(world),
            PickEvent::Click {
                surface,
                entity,
                modifiers,
                double,
                on_screen,
                place,
                ..
            } => self.click(
                world,
                self.pos_of(surface),
                entity,
                modifiers,
                (double, place),
                &on_screen,
            ),
            PickEvent::BoxSelect {
                entities,
                modifiers,
            } => self.box_select(world, &entities, modifiers),
            PickEvent::Stroke { surface, start, .. } => {
                let at = self.pos_of(surface);
                if self.line_armed(world).is_some() && !self.view.in_space {
                    self.line_stroke(world, at, start);
                } else {
                    self.stroke_to(world, at, start);
                }
            }
            PickEvent::StrokeEnd => {
                self.stroke = None;
                self.finish_line(world, false);
            }
            PickEvent::RightClick {
                surface,
                entity,
                modifiers,
                ..
            } => {
                let target = self.pos_of(surface);
                self.right_click(world, target, entity, modifiers);
            }
            PickEvent::SpaceRightClick {
                surface,
                entity,
                body,
                system,
                map_point,
                modifiers,
            } => {
                if !self.create_pick(world, surface, map_point) {
                    self.space_right_click(world, surface, entity, body, system, modifiers);
                }
            }
            PickEvent::HudClick {
                region,
                index,
                button,
                modifiers,
            } => self.hud_click(world, region, index, button, modifiers),
            // The entity under the pointer comes from `Pointed` alone (task 151): the render
            // thread's one pick a frame, on the planet and in space. A hover's own entity is the
            // planet picker's, which knows nothing of ships in space.
            PickEvent::Hover { surface, .. } => {
                let at = self.pos_of(surface);
                self.hover(world, at);
            }
            PickEvent::HoverExit => self.hovered = None,
            PickEvent::Pointed { entity } => self.hovered = entity.map(EntityId),
            PickEvent::Hotkey { ch, modifiers } => self.hotkey(world, ch, modifiers),
            PickEvent::Turn { steps } => {
                self.turn_placement(world, steps);
            }
            PickEvent::Escape => {
                self.placement = None;
                self.line = None;
                self.descend_pick = false;
                self.life_pick = false;
                self.body_pick = false;
                self.star_pick = false;
                self.ruin_pick = None;
                self.brush = None;
                self.stroke = None;
                self.attack_move = false;
                self.patrol = false;
                self.patrol_started = false;
                self.trade_pick = false;
                self.land_pick = false;
                self.ground_pick = false;
                self.jump_pick = false;
                self.drop_pick = false;
                self.delete_confirm = None;
            }
        }
    }

    /// Takes direct control of the one own unit selected (task 200), or says why not.
    fn take_control(&mut self, world: &mut OrderSink<'_>) {
        let me = self.me();
        let own = self.own_selected(world);
        let result = match own.as_slice() {
            [one] => {
                let id = one.id;
                self.direct.enter(world, me, id).map(|()| id)
            }
            [] => Err("Select one own unit to take direct control of it".to_owned()),
            _ => Err("Direct control takes one unit: select only one".to_owned()),
        };
        match result {
            Ok(id) => {
                self.set_selection(vec![id]);
                self.placement = None;
                self.line = None;
                self.attack_move = false;
                self.patrol = false;
                self.ground_pick = false;
                self.jump_pick = false;
                self.drop_pick = false;
                let greeting = self.direct.greeting();
                self.say(world, greeting);
            }
            Err(why) => self.say(world, why),
        }
    }

    /// Hands the unit under direct control back (task 200).
    fn leave_control(&mut self, world: &mut OrderSink<'_>) {
        let me = self.me();
        self.direct.leave(world, me);
    }

    /// The unit under direct control (task 200).
    pub fn controlled(&self) -> Option<EntityId> {
        self.direct.unit()
    }

    /// One tick of direct control (task 200), before the world steps: the session's orders go
    /// into `world`, the person's order sink. Returns the orders given.
    pub fn drive(&mut self, world: &mut OrderSink<'_>) -> Vec<Command> {
        let me = self.me();
        let turned = self.direct.turn(world, me);
        if let Some(notice) = turned.notice {
            self.say(world, notice);
        }
        turned.given
    }

    /// A left click: `double` is the second of a double click, `place` a hit on a place in
    /// space (a planet, a star, a system, a cluster or a route's end), which never changes the
    /// selection (task 176).
    fn click(
        &mut self,
        world: &mut OrderSink<'_>,
        at: Pos,
        entity: Option<u32>,
        mods: Modifiers,
        (double, place): (bool, bool),
        on_screen: &[u32],
    ) {
        let me = self.me();
        if self.placement.is_some() {
            self.place(world, at, mods.shift);
            return;
        }
        if self.descend_pick && !self.view.in_space {
            self.descend(world, at);
            return;
        }
        if let Some(brush) = self.brush.filter(|_| !self.view.in_space) {
            self.paint(world, brush, at);
            return;
        }
        // The pick ends once no trader is selected any more.
        self.trade_pick &= !self.selected_traders(world).is_empty();
        if self.trade_pick {
            self.pick_trade_partner(world, entity.map(EntityId), mods.shift);
            return;
        }
        // The pick ends once no aircraft that can land is selected any more.
        self.land_pick &= self
            .own_selected(world)
            .iter()
            .any(|e| can_land_aircraft(world, e));
        if self.land_pick {
            self.land_aircraft(world, Some(at), mods.shift);
            return;
        }
        // The pick ends once nothing selected can fire at the ground any more.
        self.ground_pick &= !self.ground_attackers(world).is_empty();
        if self.ground_pick {
            self.attack_ground(world, at, mods.shift);
            return;
        }
        // So do the jump and the drop once nothing selected can (task 169).
        self.jump_pick &= !self.jumpers(world).is_empty();
        if self.jump_pick {
            self.leap(world, "jump", at, mods.shift);
            return;
        }
        self.drop_pick &= !self.droppers(world).is_empty();
        if self.drop_pick {
            self.leap(world, "drop", at, mods.shift);
            return;
        }
        if self.patrol {
            let ids: Vec<EntityId> = self.own_selected(world).iter().map(|e| e.id).collect();
            let formation = self.group_formation(world);
            for id in ids {
                // The first point starts a new route (or a plain patrol); with Shift held the
                // pick stays on and each further point joins the loop.
                self.submit(
                    world,
                    id,
                    "patrol",
                    formation,
                    None,
                    Some(at),
                    self.patrol_started,
                );
            }
            self.marker(world, at, MarkerKind::Move);
            self.patrol = mods.shift;
            self.patrol_started = mods.shift;
            return;
        }
        if self.attack_move {
            let target = at;
            let ids: Vec<EntityId> = self.own_selected(world).iter().map(|e| e.id).collect();
            let formation = self.group_formation(world);
            for id in ids {
                let orbital_target = entity.filter(|_| world.orbit(id).is_some()).map(EntityId);
                // Unarmed members of the army (medics, supply carts) walk along (task 140).
                let unarmed = world
                    .entity(id)
                    .is_some_and(|e| world.rules().entity_types[&e.type_id].weapons.is_empty());
                let (kind, point, subject) = if orbital_target.is_some() {
                    ("attack", None, None)
                } else if unarmed {
                    ("move", Some(target), formation)
                } else {
                    ("attack_move", Some(target), formation)
                };
                self.submit(world, id, kind, subject, orbital_target, point, mods.shift);
            }
            self.marker(world, target, MarkerKind::Move);
            self.attack_move = mods.shift;
            return;
        }
        let Some(id) = entity.map(EntityId) else {
            // Empty space or ground clears the selection; a place in space keeps it, so its
            // double click can fly the camera there with the ships still in hand.
            if !mods.shift && !place {
                self.set_selection(Vec::new());
            }
            return;
        };
        let Some(clicked) = present(world, id) else {
            return;
        };
        if clicked.owner != me {
            self.set_selection(Vec::new());
            self.foreign = Some(id);
            return;
        }
        let type_id = clicked.type_id;
        if double {
            // Soldiers of a type bring the medics and supply carts on screen along (task 140).
            let rules = world.rules();
            let clicked_et = &rules.entity_types[&type_id];
            let with_support = of_the_army(rules, clicked_et) && !supports_army(rules, clicked_et);
            let same: Vec<EntityId> = on_screen
                .iter()
                .map(|n| EntityId(*n))
                .filter(|n| {
                    self.mine(world, *n).is_some_and(|e| {
                        e.type_id == type_id
                            || (with_support
                                && supports_army(rules, &rules.entity_types[&e.type_id]))
                    })
                })
                .collect();
            let mut next = if mods.shift {
                self.selection.clone()
            } else {
                Vec::new()
            };
            next.extend(same);
            next.push(id);
            self.set_selection(next);
            return;
        }
        let mut next = self.selection.clone();
        if mods.shift {
            if let Some(at) = next.iter().position(|n| *n == id) {
                next.remove(at);
            } else {
                next.push(id);
            }
        } else {
            next = vec![id];
        }
        self.set_selection(next);
    }

    /// Descends where the player clicked (task 76), or says why it cannot.
    fn descend(&mut self, world: &mut OrderSink<'_>, at: Pos) {
        let me = self.me();
        let command = Command {
            player: me,
            executor: EntityId(0),
            kind: "descend".into(),
            subject: None,
            target_entity: None,
            target_pos: Some(at),
            queue: false,
            text: None,
            facing: None,
        };
        match world.submit(command) {
            Ok(_) => {
                self.descend_pick = false;
                self.ordered = true;
                self.marker(world, at, MarkerKind::Move);
                self.say(world, "Descending: a city and its citizens take shape");
            }
            Err(error) => {
                let text = rejection_message(world, self.me(), &error, None);
                self.say(world, text);
            }
        }
    }

    /// A right click in space while a power of the good is in hand (task 233): creates a planet
    /// body on the orbit through the point of the system's plane, or a star at the point of the
    /// star map. Returns whether the click was taken.
    fn create_pick(
        &mut self,
        world: &mut OrderSink<'_>,
        surface: SurfacePos,
        map_point: Option<[i32; 3]>,
    ) -> bool {
        let (kind, target_pos, text) = if self.body_pick {
            let Some(frame) = self.view.frame else {
                self.say(world, "Right-click a free orbit in a star system");
                return true;
            };
            let at = frame.pos_of(surface.x as f32 / 1000.0, surface.y as f32 / 1000.0);
            (rom_sim::CREATE_BODY, Some(at), None)
        } else if self.star_pick {
            let Some(point) = map_point else {
                self.say(
                    world,
                    "Zoom out to the star cluster and right-click a point clear of every system",
                );
                return true;
            };
            let text = rom_sim::map_point_text(point.map(i64::from));
            (rom_sim::CREATE_STAR, None, Some(text))
        } else {
            return false;
        };
        let command = Command {
            player: self.me(),
            executor: EntityId(0),
            kind: kind.into(),
            subject: None,
            target_entity: None,
            target_pos,
            queue: false,
            text,
            facing: None,
        };
        match world.submit(command) {
            Ok(_) => {
                self.body_pick = false;
                self.star_pick = false;
                self.ordered = true;
            }
            Err(error) => {
                let text = rejection_message(world, self.me(), &error, None);
                self.say(world, text);
            }
        }
        true
    }

    /// Uses the power of the evil in hand (task 234) on what was right-clicked: the city of the
    /// building `entity` or whose area holds the ground `at`, the body `body` (its marker) or
    /// the planet of `at`, or the star system `system` (or that of the body). Says why it
    /// cannot.
    fn ruin(
        &mut self,
        world: &mut OrderSink<'_>,
        entity: Option<u32>,
        at: Option<Pos>,
        body: Option<u32>,
        system: Option<u32>,
    ) {
        let body = body.or(at.map(|p| p.body.0));
        let Some(power) = self.ruin_pick else {
            return;
        };
        let (kind, target_entity, target_pos) = match power {
            Action::DestroyCity => {
                // A city, or the city a building of it belongs to.
                let me = self.me();
                let city = entity
                    .map(EntityId)
                    .and_then(|id| {
                        let e = world.entity(id)?;
                        if world.is_city_type(e.type_id) {
                            Some(id)
                        } else {
                            e.city_id
                        }
                    })
                    .or_else(|| {
                        let at = at?;
                        world
                            .players()
                            .filter(|p| p.id != me && p.id != PlayerId(0))
                            .find_map(|p| world.city_covering(p.id, at))
                    });
                let Some(city) = city else {
                    self.say(world, "Right-click a city of another player on its planet");
                    return;
                };
                (rom_sim::DESTROY_CITY, Some(city), None)
            }
            Action::DestroyPlanet => {
                let Some(marker) = body.and_then(|b| world.body_marker(BodyId(b))) else {
                    self.say(
                        world,
                        "Right-click a planet or a resource body in a star system",
                    );
                    return;
                };
                (rom_sim::DESTROY_PLANET, Some(marker), None)
            }
            _ => {
                let system = system.or_else(|| {
                    body.and_then(|b| world.body(BodyId(b)))
                        .map(|info| info.system)
                });
                let at = system
                    .and_then(|s| world.space_of(s))
                    .and_then(|star| world.body_position(star));
                let Some(at) = at else {
                    self.say(
                        world,
                        "Right-click a star system on the star map or in its view",
                    );
                    return;
                };
                (rom_sim::DESTROY_STAR, None, Some(at))
            }
        };
        let command = Command {
            player: self.me(),
            executor: EntityId(0),
            kind: kind.into(),
            subject: None,
            target_entity,
            target_pos,
            queue: false,
            text: None,
            facing: None,
        };
        match world.submit(command) {
            Ok(_) => {
                self.ruin_pick = None;
                self.ordered = true;
            }
            Err(error) => {
                let text = rejection_message(world, self.me(), &error, None);
                self.say(world, text);
            }
        }
    }

    /// Brings the moon or asteroid `body` to life (task 77), or says why it cannot.
    fn bring_life(&mut self, world: &mut OrderSink<'_>, body: BodyId) {
        let me = self.me();
        let Some(marker) = world.body_marker(body) else {
            self.say(world, "Pick a moon or asteroid");
            return;
        };
        let command = Command {
            player: me,
            executor: EntityId(0),
            kind: "bring_life".into(),
            subject: None,
            target_entity: Some(marker),
            target_pos: None,
            queue: false,
            text: None,
            facing: None,
        };
        match world.submit(command) {
            Ok(_) => {
                self.life_pick = false;
                self.ordered = true;
                let name = world
                    .body(body)
                    .map_or_else(String::new, |b| b.name.clone());
                self.say(world, format!("Bringing {name} to life"));
            }
            Err(error) => {
                let text = rejection_message(world, self.me(), &error, None);
                self.say(world, text);
            }
        }
    }

    /// Replaces the planet shown with a new random world (task 258), or says why it cannot be.
    /// The brush stays in hand; the event line names the new world when it is made.
    fn regenerate(&mut self, world: &mut OrderSink<'_>) {
        let me = self.me();
        let planet = self.view.planet;
        let Some(marker) = world.body_marker(planet) else {
            self.say(
                world,
                "Generate on the globe of a planet you brought to life",
            );
            return;
        };
        let command = Command {
            player: me,
            executor: EntityId(0),
            kind: rom_sim::REGENERATE.into(),
            subject: None,
            target_entity: Some(marker),
            target_pos: None,
            queue: false,
            text: None,
            facing: None,
        };
        match world.submit(command) {
            Ok(_) => self.ordered = true,
            Err(error) => {
                let text = rejection_message(world, me, &error, None);
                self.say(world, text);
            }
        }
    }

    /// The brush in hand (tests of other modules).
    #[cfg(test)]
    pub(crate) fn brush_in_hand(&self) -> Option<DefId> {
        self.brush
    }

    /// Whether a brush stroke is under way (tests of other modules).
    #[cfg(test)]
    pub(crate) fn stroking(&self) -> bool {
        self.stroke.is_some()
    }

    /// The left button went down (`start`) or moved on with a brush in hand (task 150): paints
    /// a dab at `at` and, on a move, one every brush size along the way from the last dab, so
    /// a fast drag leaves no gap. At most [`STROKE_ORDERS_PER_SECOND`] orders a game second and
    /// [`STROKE_ORDERS_PER_EVENT`] an event; what the budget holds back is laid by the next move,
    /// from the last dab given.
    fn stroke_to(&mut self, world: &mut OrderSink<'_>, at: Pos, start: bool) {
        let Some(brush) = self.brush.filter(|_| !self.view.in_space) else {
            self.stroke = None;
            return;
        };
        let tick = world.tick();
        let spacing = world
            .rules()
            .brushes
            .get(&brush)
            .map_or(STROKE_MIN_SPACING, |b| b.radius.max(STROKE_MIN_SPACING));
        let start = start || self.stroke.is_none();
        if start {
            self.stroke = Some(BrushStroke {
                last: at,
                tiles: BTreeSet::new(),
                window: tick,
                given: 0,
            });
        }
        let stroke = self.stroke.as_mut().expect("just set");
        let samples = if start {
            vec![at]
        } else {
            stroke_samples(stroke.last, at, spacing)
        };
        let mut dabs = Vec::new();
        for dab in samples {
            if tick.saturating_sub(stroke.window) >= STROKE_WINDOW_TICKS {
                stroke.window = tick;
                stroke.given = 0;
            }
            if dabs.len() >= STROKE_ORDERS_PER_EVENT || stroke.given >= STROKE_ORDERS_PER_SECOND {
                break;
            }
            stroke.last = dab;
            if stroke.tiles.insert((
                dab.body,
                dab.face,
                dab.x.div_euclid(1000),
                dab.y.div_euclid(1000),
            )) {
                stroke.given += 1;
                dabs.push(dab);
            }
        }
        for dab in dabs {
            if !self.paint(world, brush, dab) {
                self.stroke = None;
                break;
            }
        }
    }

    /// One stroke of `brush` at `at` on the planet shown (task 77), or why it cannot be.
    fn paint(&mut self, world: &mut OrderSink<'_>, brush: DefId, at: Pos) -> bool {
        let me = self.me();
        let command = Command {
            player: me,
            executor: EntityId(0),
            kind: "paint".into(),
            subject: Some(brush),
            target_entity: None,
            target_pos: Some(at),
            queue: false,
            text: None,
            facing: None,
        };
        match world.submit(command) {
            Ok(_) => {
                self.ordered = true;
                true
            }
            Err(error) => {
                self.brush = None;
                let text = rejection_message(world, self.me(), &error, Some(brush));
                self.say(world, text);
                false
            }
        }
    }

    /// The brushes the person may paint the planet shown with, by family in rules order: none
    /// unless it brought that planet to life and may paint it.
    fn brush_families(&self, world: &World) -> Vec<(rom_rules::BrushFamily, Vec<DefId>)> {
        if self.paint_refusal(world).is_some() {
            return Vec::new();
        }
        let rules = world.rules();
        let mut by_family: BTreeMap<rom_rules::BrushFamily, Vec<DefId>> = BTreeMap::new();
        for brush in rules.brushes.values() {
            by_family.entry(brush.family).or_default().push(brush.id);
        }
        by_family
            .into_iter()
            .map(|(family, mut ids)| {
                ids.sort_by_key(|id| (rules.def(*id).sort, *id));
                (family, ids)
            })
            .collect()
    }

    /// Why the ascended person may not paint the planet shown, or `None` when it may.
    fn paint_refusal(&self, world: &World) -> Option<String> {
        if self.view.in_space {
            return Some("Paint on the globe of a planet you brought to life".into());
        }
        world.paint_check(self.me(), self.view.planet).err().map(|error| {
            let name = world
                .body(self.view.planet)
                .map_or_else(String::new, |b| b.name.clone());
            match error {
                rom_sim::SimError::NotYourLiving if !name.is_empty() => format!(
                    "You did not bring {name} to life: only a planet you brought to life is painted"
                ),
                other => rejection_message(world, self.me(), &other, None),
            }
        })
    }

    /// The hint line of the ascended painter's Build tab (task 114): the brush in hand, else the
    /// families it may paint with.
    fn paint_hint(&self, world: &World) -> Option<String> {
        let families = self.brush_families(world);
        if self.tab != PaletteTab::Build || families.is_empty() {
            return None;
        }
        if let Some(brush) = self.brush {
            return Some(format!(
                "{}\nClick or drag on the ground to paint; Escape puts the brush down",
                brush_label(world.rules(), brush)
            ));
        }
        let words: Vec<&str> = families.iter().map(|(f, _)| family_names(*f).1).collect();
        let list = match words.split_last() {
            Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
            _ => words.join(""),
        };
        Some(format!(
            "Paint {list}\nPick a family on the right, then a brush (Q to V), and click the ground"
        ))
    }

    /// The pages of the brush palette, each with its family's index: a family of more than
    /// fourteen brushes takes more than one page (the last slot holds Generate at random).
    fn brush_pages(&self, world: &World) -> Vec<(usize, Vec<(usize, DefId)>)> {
        self.brush_families(world)
            .into_iter()
            .enumerate()
            .flat_map(|(family, (_, ids))| {
                ids.chunks(REGENERATE_SLOT)
                    .map(|page| (family, page.iter().copied().enumerate().collect()))
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    fn box_select(&mut self, world: &World, entities: &[u32], mods: Modifiers) {
        let rules = world.rules();
        let units: Vec<&Entity> = entities
            .iter()
            .filter_map(|n| self.mine(world, EntityId(*n)))
            .filter(|e| rules.entity_types[&e.type_id].class == EntityClass::Unit)
            .collect();
        // A box that holds soldiers takes the army: soldiers and their medics and supply carts,
        // not the citizens and other workers among them (task 140).
        let army = |e: &Entity| of_the_army(rules, &rules.entity_types[&e.type_id]);
        let military = units
            .iter()
            .any(|e| army(e) && !rules.entity_types[&e.type_id].weapons.is_empty());
        let mut next: Vec<EntityId> = units
            .iter()
            .filter(|e| mods.ctrl || !military || army(e))
            .map(|e| e.id)
            .collect();
        if mods.shift {
            next.extend(self.selection.iter().copied());
        }
        if next.is_empty() && mods.shift {
            return;
        }
        self.set_selection(next);
    }

    /// Blasts of area weapons and fallen buildings the player sees on the planet shown, for
    /// the bombardment effects (task 75), and the stains of what was destroyed there (task 80).
    fn bombardment(&self, world: &World, hud: &mut rom_render::HudSnapshot) {
        let me = self.me();
        let body = self.view.planet;
        let tick = world.tick();
        let sees = |pos: Pos| {
            world.is_visible_on_body(
                me,
                pos.body,
                pos.face,
                pos.x.div_euclid(1000),
                pos.y.div_euclid(1000),
            )
        };
        let seed = |t: u64, pos: Pos| {
            (t as u32)
                .wrapping_mul(0x9E37_79B1)
                .wrapping_add((pos.x as u32).wrapping_mul(31))
                .wrapping_add(pos.y as u32)
        };
        hud.blasts = world
            .blasts()
            .iter()
            .filter(|b| b.pos.body == body && sees(b.pos))
            .map(|b| rom_render::HudBlast {
                face: b.pos.face,
                x: b.pos.x,
                y: b.pos.y,
                radius: b.radius.clamp(0, i64::from(i32::MAX)) as i32,
                age_ticks: tick.saturating_sub(b.tick).min(u64::from(u32::MAX)) as u32,
                seed: seed(b.tick, b.pos),
                pod: b.drop,
                owner: u8::try_from(b.owner.0).unwrap_or(u8::MAX),
            })
            .collect();
        let rules = world.rules();
        hud.wrecks = world
            .wrecks()
            .iter()
            .filter(|w| w.pos.body == body && sees(w.pos))
            .filter_map(|w| {
                let et = rules.entity_type(w.type_id)?;
                // Turned with the building (task 147).
                let (fw, fh) = rom_sim::turned_footprint(et, w.facing);
                let (fw, fh) = (fw.clamp(1, 255), fh.clamp(1, 255));
                // The plain box height the views give a building of this footprint and kind; the
                // simulation thread puts the height of its model in its place.
                let height = 1000 + (w.type_id.0 % 4) as i64 * 400 + 150 * fw.max(fh);
                Some(rom_render::HudWreck {
                    face: w.pos.face,
                    x: w.pos.x,
                    y: w.pos.y,
                    kind: w.type_id.0,
                    footprint: (fw as u8, fh as u8),
                    height: height as i32,
                    owner: u8::try_from(w.owner.0).unwrap_or(u8::MAX),
                    age_ticks: tick.saturating_sub(w.tick).min(u64::from(u32::MAX)) as u32,
                    seed: seed(w.tick, w.pos),
                })
            })
            .collect();
        // The stains where things were destroyed, where the player sees now (task 80).
        hud.stain_life_ticks = world.stain_life();
        hud.stains = world
            .stains(body)
            .filter(|s| sees(s.pos))
            .map(|s| rom_render::HudStain {
                id: s.id.0,
                face: s.pos.face,
                x: s.pos.x,
                y: s.pos.y,
                radius: i32::try_from(s.radius).unwrap_or(i32::MAX),
                tick: s.tick,
                building: rules
                    .entity_type(s.type_id)
                    .is_some_and(|et| et.class == rom_rules::EntityClass::Building),
                owner: u8::try_from(s.owner.0).unwrap_or(u8::MAX),
                // The simulation thread puts the model it was drawn with in.
                model: None,
            })
            .collect();
    }

    /// The Energy Shield domes the player sees on the planet shown and the blows they took
    /// lately (task 157).
    fn shields(&self, world: &World, hud: &mut rom_render::HudSnapshot) {
        let me = self.me();
        let body = self.view.planet;
        let tick = world.tick();
        let sees = |pos: Pos| {
            world.is_visible_on_body(
                me,
                pos.body,
                pos.face,
                pos.x.div_euclid(1000),
                pos.y.div_euclid(1000),
            )
        };
        let dome = |id: rom_sim::EntityId| {
            let e = world
                .entity(id)
                .filter(|e| e.pos.body == body && sees(e.pos))?;
            let view = world.shield_view(id).filter(|v| v.max > 0)?;
            Some((e.pos, view))
        };
        let clamp = |v: i64| i32::try_from(v).unwrap_or(i32::MAX);
        hud.shields.clear();
        hud.shields
            .extend(world.shield_pools().filter_map(|(id, _)| {
                let (pos, view) = dome(id)?;
                Some(rom_render::HudShield {
                    id: id.0,
                    face: pos.face,
                    x: pos.x,
                    y: pos.y,
                    reach: clamp(view.reach),
                    charge: (view.pool.clamp(0, view.max) * 1000 / view.max.max(1)) as u16,
                })
            }));
        hud.shield_hits.clear();
        hud.shield_hits
            .extend(world.shield_hits().iter().filter_map(|hit| {
                let (pos, view) = dome(hit.shield)?;
                // Offsets from the dome's centre on its face; a point on another face has none.
                let offset = |p: Pos| {
                    (p.body == pos.body && p.face == pos.face).then(|| (p.x - pos.x, p.y - pos.y))
                };
                Some(rom_render::HudShieldHit {
                    id: hit.shield.0,
                    face: pos.face,
                    x: pos.x,
                    y: pos.y,
                    reach: clamp(view.reach),
                    at: offset(hit.at).unwrap_or((0, 0)),
                    from: hit.from.and_then(offset),
                    age_ticks: tick.saturating_sub(hit.tick).min(u64::from(u32::MAX)) as u32,
                })
            }));
    }

    /// The energy fields standing between shield emitters on the planet shown, where the player
    /// sees either end (task 156). A field across a face edge is left out.
    fn fields(&self, world: &World, hud: &mut rom_render::HudSnapshot) {
        let me = self.me();
        let body = self.view.planet;
        let sees = |pos: Pos| {
            world.is_visible_on_body(
                me,
                pos.body,
                pos.face,
                pos.x.div_euclid(1000),
                pos.y.div_euclid(1000),
            )
        };
        hud.fields.clear();
        hud.fields.extend(
            world
                .field_links()
                .iter()
                .filter(|l| {
                    l.up && l.start.body == body
                        && l.end.body == body
                        && l.start.face == l.end.face
                        && (sees(l.start) || sees(l.end))
                })
                .map(|l| rom_render::HudField {
                    id: l.from.0,
                    face: l.start.face,
                    from: (l.start.x, l.start.y),
                    to: (l.end.x, l.end.y),
                }),
        );
    }

    /// The patrols of the selected units on the planet shown: between their ends on the ground,
    /// all the way round the great circle through them in orbit.
    fn patrols(&self, world: &World) -> Vec<rom_render::HudPatrol> {
        let surface = |p: Pos| SurfacePos {
            face: p.face,
            x: i64::from(p.x),
            y: i64::from(p.y),
        };
        self.own_selected(world)
            .iter()
            .filter_map(|e| {
                let order = e.orders().front().filter(|o| o.kind == "patrol")?;
                if e.orders().iter().filter(|o| o.kind == "patrol").count() > 1 {
                    return None;
                }
                let (from, to) = (order.home?, order.target_pos?);
                if from.body != self.view.planet || to.body != self.view.planet {
                    return None;
                }
                let orbit = world.orbit(e.id).is_some();
                let ends = world.sphere_point(from).zip(world.sphere_point(to));
                let span = match ends.filter(|_| orbit) {
                    Some((a, b)) => {
                        let (a, b) = (a.map(f64::from), b.map(f64::from));
                        let length = |v: [f64; 3]| v.iter().map(|c| c * c).sum::<f64>().sqrt();
                        let dot: f64 =
                            (0..3).map(|i| a[i] * b[i]).sum::<f64>() / (length(a) * length(b));
                        let angle = dot.clamp(-1.0, 1.0).acos();
                        if angle < 1e-4 {
                            return None;
                        }
                        (std::f64::consts::TAU / angle * 1000.0) as u32
                    }
                    None => 1000,
                };
                Some(rom_render::HudPatrol {
                    from: surface(from),
                    to: surface(to),
                    span_milli: span,
                    lift_milli: if orbit { ORBIT_LIFT_MILLI } else { 0 },
                    entity: e.id.0,
                    route_owner: None,
                })
            })
            .chain(self.own_selected(world).into_iter().flat_map(|e| {
                // A loop: the queued patrol points in order, and back from the last to the first.
                let points: Vec<Pos> = e
                    .orders()
                    .iter()
                    .filter(|o| o.kind == "patrol")
                    .filter_map(|o| o.target_pos)
                    .collect();
                let owner = u8::try_from(e.owner.0).unwrap_or(u8::MAX);
                let count = if points.len() > 1 { points.len() } else { 0 };
                (0..count)
                    .filter_map(|i| {
                        let (from, to) = (points[i], points[(i + 1) % count]);
                        if from.body != self.view.planet || to.body != self.view.planet {
                            return None;
                        }
                        Some(rom_render::HudPatrol {
                            from: surface(from),
                            to: surface(to),
                            span_milli: 1000,
                            lift_milli: 0,
                            entity: e.id.0,
                            route_owner: Some(owner),
                        })
                    })
                    .collect::<Vec<_>>()
            }))
            .collect()
    }

    fn marker(&mut self, world: &World, pos: Pos, kind: MarkerKind) {
        if self.view.in_space
            || world
                .body(pos.body)
                .is_some_and(|b| b.kind == rom_rules::BodyKind::Star)
        {
            return;
        }
        self.markers.push(Marker {
            pos,
            kind,
            tick: world.tick(),
        });
    }

    fn right_click(
        &mut self,
        world: &mut OrderSink<'_>,
        target: Pos,
        entity: Option<u32>,
        mods: Modifiers,
    ) {
        // A power of the evil in hand (task 234): the city or the planet clicked.
        if self.ruin_pick.is_some() {
            self.ruin(world, entity, Some(target), None, None);
            return;
        }
        // While a line is dragged a right click drops a gate there (task 147b).
        if self.drop_gate(world, Some(target)) {
            return;
        }
        if self.placement.take().is_some() {
            self.line = None;
            return;
        }
        // Armed for the ground, a right click fires there too.
        self.ground_pick &= !self.ground_attackers(world).is_empty();
        if self.ground_pick {
            self.attack_ground(world, target, mods.shift);
            return;
        }
        // And armed for a jump or a drop, it jumps or drops there (task 169).
        self.jump_pick &= !self.jumpers(world).is_empty();
        if self.jump_pick {
            self.leap(world, "jump", target, mods.shift);
            return;
        }
        self.drop_pick &= !self.droppers(world).is_empty();
        if self.drop_pick {
            self.leap(world, "drop", target, mods.shift);
            return;
        }
        // Units sent into a stellarator go through it (task 235).
        if let Some(ring) = entity.map(EntityId).filter(|id| world.is_stellarator(*id)) {
            self.go_through(world, ring, mods.shift);
            return;
        }
        let (kind, mend) = self.right_target(world, entity);
        // A group walks in the formation picked for it (task 143).
        let formation = self.group_formation(world);
        let mut issued = false;
        let mut flash: Option<bool> = None;
        let mut riders = Vec::new();
        for id in self.right_executors(world) {
            let Some(order) =
                self.right_order(world, &kind, mend, id, target, formation, mods.shift)
            else {
                continue;
            };
            // A unit clicked with sea transports selected boards the first of them (task 167).
            let executor = match order.rider {
                Some(rider) if riders.contains(&rider) => continue,
                Some(rider) => {
                    riders.push(rider);
                    rider
                }
                None => id,
            };
            let given = self.submit(
                world,
                executor,
                order.kind,
                order.subject,
                order.target_entity,
                order.target_pos,
                order.queue,
            );
            issued |= given;
            if given && let Some(badge) = order.badge {
                flash = Some(flash.unwrap_or(false) || badge.hostile());
            }
        }
        // The target of an order given on an entity flashes (task 151).
        if let (Some(hostile), Some(target)) = (flash, entity.map(EntityId)) {
            self.flash(world, target, hostile);
        }
        if issued {
            let kind = if matches!(kind, pointer::RightTarget::Enemy(_)) {
                MarkerKind::Attack
            } else {
                MarkerKind::Move
            };
            let at = match entity.map(EntityId).and_then(|id| world.entity(id)) {
                Some(e) => e.pos,
                None => target,
            };
            self.marker(world, at, kind);
            self.attack_move = false;
            self.patrol = false;
            self.patrol_started = false;
            self.trade_pick = false;
            self.land_pick = false;
        }
    }

    /// Sends the selected own units into stellarator `ring` (task 235): each walks to it and,
    /// while it dials a link, comes out at the other end; shift queues it.
    fn go_through(&mut self, world: &mut OrderSink<'_>, ring: EntityId, shift: bool) {
        let me = self.me();
        let units: Vec<EntityId> = self
            .own_selected(world)
            .iter()
            .filter(|e| e.owner == me && rules_class(world, e) == EntityClass::Unit)
            .map(|e| e.id)
            .collect();
        let mut issued = false;
        for id in units {
            issued |= self.submit(
                world,
                id,
                rom_sim::GO_THROUGH,
                None,
                Some(ring),
                None,
                shift,
            );
        }
        if issued {
            self.flash(world, ring, false);
            if let Some(at) = world.entity(ring).map(|e| e.pos) {
                self.marker(world, at, MarkerKind::Move);
            }
            if world.stellarator_link(ring).is_none() {
                self.say(
                    world,
                    "Dial an address from this stellarator to send them through",
                );
            }
        }
    }

    /// Whether the next click on the ground fires at it (task 142), or is where the selection
    /// jumps or drops its troops (task 169).
    pub fn aiming(&self, world: &World) -> bool {
        (self.ground_pick && !self.ground_attackers(world).is_empty())
            || (self.jump_pick && !self.jumpers(world).is_empty())
            || (self.drop_pick && !self.droppers(world).is_empty())
    }

    /// The selected own units that can jump (task 169).
    fn jumpers(&self, world: &World) -> Vec<EntityId> {
        self.own_selected(world)
            .iter()
            .filter(|e| world.jump_range(e.id) > 0)
            .map(|e| e.id)
            .collect()
    }

    /// The selected own ships in orbit with troops aboard that can be dropped (task 169).
    fn droppers(&self, world: &World) -> Vec<EntityId> {
        self.own_selected(world)
            .iter()
            .filter(|e| world.orbit(e.id).is_some() && !world.droppable_passengers(e.id).is_empty())
            .map(|e| e.id)
            .collect()
    }

    /// Orders every selected jumper to jump to `at`, or every selected ship in orbit to drop
    /// its troops there (`kind`); Shift queues the order and keeps the pick on (task 169).
    fn leap(&mut self, world: &mut OrderSink<'_>, kind: &str, at: Pos, shift: bool) {
        let executors = if kind == "jump" {
            self.jumpers(world)
        } else {
            self.droppers(world)
        };
        let mut issued = false;
        for id in executors {
            issued |= self.submit(world, id, kind, None, None, Some(at), shift);
        }
        if issued {
            self.marker(world, at, MarkerKind::Move);
        }
        if kind == "jump" {
            self.jump_pick = shift;
        } else {
            self.drop_pick = shift;
        }
    }

    /// The selected own units whose weapons can fire at the ground (task 142).
    fn ground_attackers(&self, world: &World) -> Vec<EntityId> {
        self.own_selected(world)
            .iter()
            .filter(|e| world.attacks_ground(e.type_id))
            .map(|e| e.id)
            .collect()
    }

    /// Orders every selected unit that can fire at the ground at `at`; Shift queues the order
    /// and keeps the pick on for another point.
    fn attack_ground(&mut self, world: &mut OrderSink<'_>, at: Pos, shift: bool) {
        let mut issued = false;
        for id in self.ground_attackers(world) {
            issued |= self.submit(world, id, "attack_ground", None, None, Some(at), shift);
        }
        if issued {
            self.marker(world, at, MarkerKind::Ground);
        }
        self.ground_pick = shift;
    }

    /// The selected own entities that may be deleted now, in id order.
    fn deletable(&self, world: &World) -> Vec<EntityId> {
        let me = self.me();
        self.own_selected(world)
            .iter()
            .filter(|e| e.owner == me && world.can_delete(e.id))
            .map(|e| e.id)
            .collect()
    }

    /// The selected own units a `call_up` (workers with a call-up) or `stand_down` (militia)
    /// applies to, wherever they stand (task 141).
    fn militia_units(&self, world: &World, kind: &str) -> Vec<EntityId> {
        let me = self.me();
        self.own_selected(world)
            .iter()
            .filter(|e| {
                e.owner == me
                    && if kind == rom_sim::CALL_UP {
                        world.calls_up(e.type_id)
                    } else {
                        world.is_militia_type(e.type_id)
                    }
            })
            .map(|e| e.id)
            .collect()
    }

    /// The Delete key or button: deletes the selected own units and unfinished buildings at
    /// once; a finished building in the selection asks "Delete?" first, and a second Delete
    /// answers yes.
    fn delete_selected(&mut self, world: &mut OrderSink<'_>) {
        let ids = self.deletable(world);
        if ids.is_empty() {
            if !self.own_selected(world).is_empty() {
                self.say(
                    world,
                    rejection_message(world, self.me(), &SimError::CannotDelete, None),
                );
            }
            return;
        }
        let finished = ids.iter().any(|id| {
            world.entity(*id).is_some_and(|e| {
                rules_class(world, e) == EntityClass::Building && e.build_progress.is_none()
            })
        });
        if finished
            && self
                .delete_confirm
                .as_ref()
                .is_none_or(|(asked, _)| *asked != ids)
        {
            let slot = self
                .palette(world)
                .and_then(|(_, actions)| {
                    actions
                        .iter()
                        .find(|(_, a)| matches!(a, Action::Delete))
                        .map(|(s, _)| *s)
                })
                .unwrap_or(DELETE_SLOT);
            self.delete_confirm = Some((ids, slot));
            self.attack_move = false;
            self.patrol = false;
            self.ground_pick = false;
            self.jump_pick = false;
            self.drop_pick = false;
            return;
        }
        self.delete_confirm = None;
        for id in ids {
            self.submit(world, id, "delete", None, None, None, false);
        }
    }

    /// Lands the selected aircraft at `at` (open ground or an own airfield, each on a free spot
    /// near it), or each where it is when `at` is `None` (task 123); the pick stays armed with
    /// shift.
    fn land_aircraft(&mut self, world: &mut OrderSink<'_>, at: Option<Pos>, shift: bool) {
        let planes: Vec<(EntityId, Pos)> = self
            .own_selected(world)
            .iter()
            .filter(|e| can_land_aircraft(world, e))
            .map(|e| (e.id, e.pos))
            .collect();
        let mut landing = false;
        for (id, here) in planes {
            landing |= self.submit(
                world,
                id,
                "land",
                None,
                None,
                Some(at.unwrap_or(here)),
                shift,
            );
        }
        if landing && let Some(at) = at {
            self.marker(world, at, MarkerKind::Move);
        }
        self.land_pick = shift && at.is_some();
    }

    /// The own selected units that run trade routes (caravans, space freighters).
    fn selected_traders(&self, world: &World) -> Vec<EntityId> {
        self.own_selected(world)
            .iter()
            .filter(|e| runs_routes(world, e.type_id))
            .map(|e| e.id)
            .collect()
    }

    /// The click while picking a trade partner: a city takes the selected traders' route;
    /// anything else says what to pick and keeps the pick open.
    fn pick_trade_partner(
        &mut self,
        world: &mut OrderSink<'_>,
        entity: Option<EntityId>,
        shift: bool,
    ) {
        let city = entity
            .and_then(|id| world.entity(id))
            .filter(|e| is_city(world, e))
            .map(|e| (e.id, e.pos));
        let Some((city, at)) = city else {
            let hint = self.trade_hint(world);
            self.say(world, hint);
            return;
        };
        let mut issued = false;
        for id in self.selected_traders(world) {
            issued |= self.submit(world, id, "trade", None, Some(city), None, shift);
        }
        if issued {
            self.marker(world, at, MarkerKind::Move);
        }
        self.trade_pick = false;
    }

    /// What to pick for a trade route: for a space freighter a city on another planet of its
    /// system (or of another system once interstellar trade is researched), for a caravan another
    /// city of its world.
    fn trade_hint(&self, world: &World) -> String {
        let me = self.me();
        let freighter = self
            .selected_traders(world)
            .into_iter()
            .filter_map(|id| world.entity(id))
            .any(|e| world.is_spacecraft_type(e.type_id));
        if !freighter {
            return "Pick another city of yours or an ally's for the trade route".into();
        }
        if world.rule_enabled(me, rom_sim::RULE_INTERSTELLAR_TRADE) {
            "Pick a city on another planet of this system, or in another star system".into()
        } else {
            "Pick a city on another planet of this system".into()
        }
    }

    /// Why `trader` cannot run a route to `city`, in words for the player.
    fn trade_refusal(
        world: &World,
        me: PlayerId,
        trader: &Entity,
        city: &Entity,
        error: &SimError,
    ) -> String {
        let space = world.is_spacecraft_type(trader.type_id);
        let here = world.orbit(trader.id).map_or(trader.pos.body, |o| o.body);
        match error {
            SimError::NotATradePartner if space && city.pos.body == here => {
                "the same planet as the freighter".into()
            }
            SimError::NoHomeCity if space => "no city of yours where the freighter is".into(),
            _ => {
                let mut words = rejection_message(world, me, error, None);
                if let Some(first) = words.get_mut(..1) {
                    first.make_ascii_lowercase();
                }
                words
            }
        }
    }

    /// The cities on the planet shown that the selected trader could run a route to, while a
    /// trade partner is being picked.
    fn trade_targets(&self, world: &World) -> Vec<u32> {
        let me = self.me();
        let Some(trader) = self.selected_traders(world).first().copied() else {
            return Vec::new();
        };
        if !self.trade_pick || self.view.in_space {
            return Vec::new();
        }
        world
            .entities()
            .filter(|e| e.pos.body == self.view.planet && is_city(world, e))
            .filter(|e| world.trade_offer(me, trader, e.id).is_ok())
            .map(|e| e.id.0)
            .collect()
    }

    /// Own ships selected, in space (not between systems) and able to move.
    fn selected_ships(&self, world: &World) -> Vec<EntityId> {
        let rules = world.rules();
        self.own_selected(world)
            .iter()
            .filter(|e| world.entity(e.id).is_some())
            .filter(|e| in_space(world, e) && rules.entity_types[&e.type_id].movement.is_some())
            .map(|e| e.id)
            .collect()
    }

    fn order_orbit(
        &mut self,
        world: &mut OrderSink<'_>,
        ship: EntityId,
        body: BodyId,
        queue: bool,
    ) -> bool {
        let Some(marker) = world.body_marker(body) else {
            self.say(world, "That body cannot be orbited");
            return false;
        };
        let formation = self.group_formation(world);
        self.submit(world, ship, "orbit", formation, Some(marker), None, queue)
    }

    fn order_travel(
        &mut self,
        world: &mut OrderSink<'_>,
        ship: EntityId,
        system: u32,
        queue: bool,
    ) -> bool {
        let Some(at) = world
            .space_of(system)
            .and_then(|star| world.body_position(star))
        else {
            self.say(world, "That system cannot be reached");
            return false;
        };
        let formation = self.group_formation(world);
        self.submit(world, ship, "travel", formation, None, Some(at), queue)
    }

    /// A right click in space: attack a ship, orbit a body, travel to a system or move. A body or
    /// a point of another system's plane sends the ship there along the routes (task 111): it
    /// arrives at that point if the player has explored the system, at its edge if not.
    fn space_right_click(
        &mut self,
        world: &mut OrderSink<'_>,
        surface: SurfacePos,
        entity: Option<u32>,
        body: Option<u32>,
        system: Option<u32>,
        mods: Modifiers,
    ) {
        let me = self.me();
        if self.ruin_pick.is_some() {
            self.ruin(world, entity, None, body, system);
            return;
        }
        if self.life_pick
            && let Some(body) = body
        {
            self.bring_life(world, BodyId(body));
            return;
        }
        // A building that lifted off (task 170b) flies to the place of the body clicked (the
        // orbit of a planet), to the star of the system clicked, or to the point; it never
        // attacks.
        let buildings: Vec<EntityId> = self
            .own_selected(world)
            .iter()
            .filter(|e| world.airborne(e.id))
            .map(|e| e.id)
            .collect();
        if !buildings.is_empty() {
            let point = self
                .view
                .frame
                .map(|f| f.pos_of(surface.x as f32 / 1000.0, surface.y as f32 / 1000.0));
            let to = body
                .and_then(|b| world.body_position(BodyId(b)))
                .or_else(|| {
                    system
                        .and_then(|s| world.space_of(s))
                        .and_then(|star| world.body_position(star))
                })
                .or(point);
            if let Some(to) = to {
                for id in buildings {
                    self.submit(world, id, "fly", None, None, Some(to), false);
                }
            }
        }
        let ships = self.selected_ships(world);
        let foe = entity
            .map(EntityId)
            .and_then(|id| world.entity(id))
            .filter(|e| Self::is_enemy(world, me, e))
            .map(|e| e.id);
        let point = self
            .view
            .frame
            .map(|f| f.pos_of(surface.x as f32 / 1000.0, surface.y as f32 / 1000.0));
        let formation = self.group_formation(world);
        for id in ships {
            let armed = world
                .entity(id)
                .is_some_and(|e| !world.rules().entity_types[&e.type_id].weapons.is_empty());
            let here = world
                .entity(id)
                .and_then(|e| world.body(e.pos.body))
                .map(|b| b.system);
            let elsewhere = |world: &World, body: BodyId| {
                world.body(body).is_some_and(|b| Some(b.system) != here)
            };
            if let (Some(foe), true) = (foe, armed) {
                if self.submit(world, id, "attack", None, Some(foe), None, mods.shift) {
                    // The ship attacked flashes red (task 151).
                    self.flash(world, foe, true);
                }
            } else if let Some(body) = body.map(BodyId) {
                if elsewhere(world, body)
                    && let Some(at) = world.body_position(body)
                {
                    self.submit(world, id, "travel", formation, None, Some(at), mods.shift);
                } else {
                    self.order_orbit(world, id, body, mods.shift);
                }
            } else if let Some(system) = system {
                self.order_travel(world, id, system, mods.shift);
            } else if let Some(at) = point {
                let kind = if elsewhere(world, at.body) {
                    "travel"
                } else {
                    "move"
                };
                self.submit(world, id, kind, formation, None, Some(at), mods.shift);
            }
        }
    }

    /// The Orbit button: every selected ship holds the nearest body of its system.
    fn orbit_nearest(&mut self, world: &mut OrderSink<'_>) {
        for id in self.selected_ships(world) {
            let Some(ship) = world.entity(id) else {
                continue;
            };
            let system = world.body(ship.pos.body).map(|b| b.system);
            let near = world
                .bodies()
                .iter()
                .filter(|b| Some(b.system) == system && b.kind != rom_rules::BodyKind::Star)
                .filter_map(|b| {
                    let at = world.body_position(b.id)?;
                    Some((world.distance(ship.pos, at)?, b.id))
                })
                .min();
            if let Some((_, body)) = near {
                self.order_orbit(world, id, body, false);
            }
        }
    }

    /// The Unload button: a landed carrier sets everyone down around itself; a launching carrier
    /// in orbit sends its craft out; anything else in orbit must land first; a sea transport sets
    /// them ashore when land is in reach (task 167).
    fn unload_selected(&mut self, world: &mut OrderSink<'_>) {
        let carriers: Vec<EntityId> = self
            .own_selected(world)
            .iter()
            .filter(|e| !world.passengers(e.id).is_empty())
            .map(|e| e.id)
            .collect();
        for id in carriers {
            let launches = world.orbit(id).is_some() && world.launches_craft(id);
            let sea = world
                .entity(id)
                .is_some_and(|e| world.is_sea_carrier_type(e.type_id));
            if sea {
                // At sea they step ashore onto land within reach (task 167).
                if world.shore_in_reach(id) {
                    self.submit(world, id, "unload", None, Some(id), None, false);
                } else {
                    self.say(
                        world,
                        "Sail to a coast first: troops step ashore within three tiles of land",
                    );
                }
            } else if world.is_landed(id) || launches {
                self.submit(world, id, "unload", None, Some(id), None, false);
            } else {
                self.say(
                    world,
                    "Land the ship first: troops leave it only on the ground",
                );
            }
        }
    }

    /// The Travel button: every selected ship goes to the system the camera is anchored to, or,
    /// when that is its own, to the nearest system along a route.
    fn travel_on(&mut self, world: &mut OrderSink<'_>) {
        for id in self.selected_ships(world) {
            let Some(ship) = world.entity(id) else {
                continue;
            };
            let Some(here) = world.body(ship.pos.body).map(|b| b.system) else {
                continue;
            };
            let target = self.view.system.filter(|s| *s != here).or_else(|| {
                world
                    .routes()
                    .iter()
                    .filter_map(|r| {
                        let other = if r.system_a == here {
                            r.system_b
                        } else if r.system_b == here {
                            r.system_a
                        } else {
                            return None;
                        };
                        Some((r.length, other))
                    })
                    .min()
                    .map(|(_, other)| other)
            });
            match target {
                Some(system) => {
                    self.order_travel(world, id, system, false);
                }
                None => self.say(world, "No system to travel to"),
            }
        }
    }

    fn hotkey(&mut self, world: &mut OrderSink<'_>, ch: char, mods: Modifiers) {
        // G drops a gate at the pointer into the line being dragged (task 147b).
        if ch.eq_ignore_ascii_case(&'g') && self.drop_gate(world, None) {
            return;
        }
        // R turns the building being placed 45° clockwise, Shift+R back (task 165).
        if ch.eq_ignore_ascii_case(&'r')
            && !mods.ctrl
            && !mods.alt
            && self.turn_placement(world, if mods.shift { -1 } else { 1 })
        {
            return;
        }
        if ch == DELETE_KEY {
            self.delete_selected(world);
            return;
        }
        // Alt+1 to Alt+9 pick a formation for the movers selected (task 143).
        if mods.alt
            && !mods.ctrl
            && let Some(digit) = ch.to_digit(10)
        {
            if !self.movers(world).is_empty()
                && let Some(formation) = self.formation_hotkey(world, digit)
            {
                self.pick_formation(world, formation);
            }
            return;
        }
        if let Some(group) = ch.to_digit(10).map(|d| d as usize) {
            if mods.ctrl {
                let own: Vec<EntityId> = self.own_selected(world).iter().map(|e| e.id).collect();
                self.groups[group] = own;
                return;
            }
            let alive: Vec<EntityId> = self.groups[group]
                .iter()
                .copied()
                .filter(|id| self.mine(world, *id).is_some())
                .collect();
            if alive.is_empty() {
                return;
            }
            let twice = self.last_group.is_some_and(|(g, at)| {
                g == group && world.tick().saturating_sub(at) <= GROUP_DOUBLE_TICKS
            });
            self.last_group = Some((group, world.tick()));
            if twice {
                let topology = alive
                    .first()
                    .and_then(|id| world.entity(*id))
                    .and_then(|e| {
                        world.surface(world.orbit(e.id).map_or(e.pos.body, |orbit| orbit.body))
                    })
                    .map_or_else(|| world.topology(), |s| s.topology());
                self.focus = match topology {
                    Topology::Flat { .. } => {
                        let (mut x, mut y) = (0.0, 0.0);
                        for id in &alive {
                            if let Some(e) = world.entity(*id) {
                                x += e.pos.x as f32 / 1000.0;
                                y += e.pos.y as f32 / 1000.0;
                            }
                        }
                        let count = alive.len() as f32;
                        Some(Pos::flat(
                            (x / count * 1000.0).round() as i32,
                            (y / count * 1000.0).round() as i32,
                        ))
                    }
                    // Face coordinates do not average across faces: centre on the first member.
                    Topology::Cube(_) => alive
                        .first()
                        .and_then(|id| world.entity(*id))
                        .map(|e| world.orbit(e.id).map_or(e.pos, |orbit| orbit.pos)),
                };
            }
            self.set_selection(alive);
            return;
        }
        if let Some(slot) = slot_of_key(ch) {
            let has_button = self
                .palette(world)
                .is_some_and(|(_, buttons)| buttons.iter().any(|(s, _)| *s == slot));
            if has_button {
                self.press_slot(world, slot, mods.shift);
                return;
            }
        }
        if ch.eq_ignore_ascii_case(&'a') && self.can_attack_move(world) {
            self.attack_move = !self.attack_move;
        }
    }

    fn can_attack_move(&self, world: &World) -> bool {
        let rules = world.rules();
        self.own_selected(world).iter().any(|e| {
            let et = &rules.entity_types[&e.type_id];
            et.movement.is_some() && !et.weapons.is_empty()
        })
    }

    fn hud_click(
        &mut self,
        world: &mut OrderSink<'_>,
        region: HudRegionKind,
        index: usize,
        button: PointerButton,
        mods: Modifiers,
    ) {
        match region {
            HudRegionKind::DataTab if button == PointerButton::Left => {
                self.data_tab = index.min(4);
            }
            HudRegionKind::PaletteTab if button == PointerButton::Left => {
                if let (Some(tab), Some((palette, _))) =
                    (PaletteTab::from_index(index), self.palette(world))
                {
                    if palette.tabs[index] {
                        self.tab = tab;
                        self.page = None;
                        self.order_chosen = tab == PaletteTab::Order;
                    } else if !palette.tab_notes[index].is_empty() {
                        // A closed tab says why it is closed.
                        let note = palette.tab_notes[index].clone();
                        self.say(world, note);
                    }
                }
            }
            HudRegionKind::PaletteGroup if button == PointerButton::Left => {
                // The first page of that group (task 114: a brush family).
                if let Some(page) = self
                    .brush_pages(world)
                    .iter()
                    .position(|(family, _)| *family == index)
                {
                    self.page = Some(page);
                }
            }
            HudRegionKind::PaletteArrow if button == PointerButton::Left => {
                if let Some((palette, _)) = self.palette(world)
                    && palette.pages > 1
                {
                    self.page = Some(if index == 0 {
                        (palette.page + palette.pages - 1) % palette.pages
                    } else {
                        (palette.page + 1) % palette.pages
                    });
                }
            }
            HudRegionKind::CommandSlot if button == PointerButton::Left => {
                self.press_slot(world, index, mods.shift);
            }
            HudRegionKind::QueueItem if button == PointerButton::Right => {
                self.cancel_queued(world, index);
            }
            HudRegionKind::InsideWorker | HudRegionKind::InsideWorkerAll
                if button == PointerButton::Left =>
            {
                let inside = self.inside_workers(world);
                let Some(&worker) = inside.get(index) else {
                    return;
                };
                let ids: Vec<EntityId> = if region == HudRegionKind::InsideWorkerAll {
                    // Every worker of that type inside the building.
                    let kind = world.entity(worker).map(|w| w.type_id);
                    inside
                        .iter()
                        .copied()
                        .filter(|id| world.entity(*id).map(|w| w.type_id) == kind)
                        .collect()
                } else {
                    vec![worker]
                };
                let mut next: Vec<EntityId> = if mods.shift {
                    // Shift adds to the workers and units already chosen, not to the building.
                    self.own_selected(world)
                        .iter()
                        .filter(|e| rules_class(world, e) == EntityClass::Unit)
                        .map(|e| e.id)
                        .collect()
                } else {
                    Vec::new()
                };
                next.extend(ids);
                self.set_selection(next);
            }
            HudRegionKind::SelectionTile if button == PointerButton::Left => {
                let types = self.tile_types(world);
                if let Some(type_id) = types.get(index) {
                    let keep: Vec<EntityId> = self
                        .own_selected(world)
                        .iter()
                        .filter(|e| e.type_id == *type_id)
                        .map(|e| e.id)
                        .collect();
                    self.set_selection(keep);
                }
            }
            _ => {}
        }
    }

    /// The workers inside the single selected own building, in strip order (at most twelve).
    fn inside_workers(&self, world: &World) -> Vec<EntityId> {
        let me = self.me();
        match self.own_selected(world).as_slice() {
            [one] if one.owner == me => {
                let mut ids = world.occupants(one.id);
                if ids.is_empty() {
                    ids = world.passengers(one.id);
                }
                ids.truncate(12);
                ids
            }
            _ => Vec::new(),
        }
    }

    /// Types of the multi-selection tiles, in tile order.
    fn tile_types(&self, world: &World) -> Vec<DefId> {
        let mut types: Vec<DefId> = self.own_selected(world).iter().map(|e| e.type_id).collect();
        types.sort();
        types.dedup();
        types.truncate(12);
        types
    }

    // ----- palette -------------------------------------------------------------------------

    /// The dial pad of stellarator `ring` (task 235): the buttons that close the link it dials,
    /// dial the address typed and erase a symbol, then a page at a time the symbols 0-9 and A-Z,
    /// then the player's address book, each entry dialled with one click.
    fn dial_pad(&self, world: &World, ring: EntityId) -> (HudPalette, Vec<(usize, Action)>) {
        use crate::stellarator_view::{FIXED_SLOTS, PAD_PAGES, PER_PAGE};
        let book = world.stellarator_book(self.me());
        let book_pages = book.len().div_ceil(PER_PAGE).max(1);
        let pages = PAD_PAGES + book_pages;
        let page = self.page.unwrap_or(0).min(pages - 1);
        let shown = self.dial_pad.shown(ring);
        let page_name = if page < PAD_PAGES {
            let first = char::from(crate::stellarator_view::SYMBOLS[page * PER_PAGE]);
            let last = char::from(crate::stellarator_view::SYMBOLS[page * PER_PAGE + PER_PAGE - 1]);
            format!("Dial pad {first}-{last} · {shown}")
        } else {
            format!("Address book · {shown}")
        };
        let mut palette = HudPalette {
            tab: PaletteTab::Order,
            tabs: [false, true, false, false],
            pages,
            page,
            page_name,
            ..HudPalette::default()
        };
        palette.tab_notes[1] = if book.is_empty() {
            "Type a star system's address, three symbols 0-9 and A-Z, and dial it; addresses \
             that answer go into your address book"
                .into()
        } else {
            "Type an address and dial it, or dial one from your address book".into()
        };
        let mut actions = vec![
            (0, Action::CloseLink),
            (1, Action::DialTyped),
            (2, Action::DialErase),
        ];
        if page < PAD_PAGES {
            actions.extend(
                (0..PER_PAGE).map(|n| (FIXED_SLOTS + n, Action::DialSymbol(page * PER_PAGE + n))),
            );
        } else {
            actions.extend(
                book.iter()
                    .skip((page - PAD_PAGES) * PER_PAGE)
                    .take(PER_PAGE)
                    .enumerate()
                    .map(|(n, (address, _))| (FIXED_SLOTS + n, Action::Redial(*address))),
            );
        }
        palette.buttons = actions
            .iter()
            .map(|(slot, action)| self.button(world, world.rules(), *slot, *action, &[]))
            .collect();
        (palette, actions)
    }

    /// The stellarator whose dial pad the palette shows: one inspected with nothing selected.
    fn dialing_ring(&self, world: &World) -> Option<EntityId> {
        self.foreign
            .filter(|id| self.selection.is_empty() && world.is_stellarator(*id))
    }

    /// The palette of the current selection, with the action behind each slot.
    /// The palette the HUD shows for the current selection, tab and page (the autopilot reads
    /// it to find a button, as a person reads the screen).
    pub fn hud_palette(&self, world: &World) -> Option<rom_render::HudPalette> {
        self.palette(world).map(|(palette, _)| palette)
    }

    fn palette(&self, world: &World) -> Option<(HudPalette, Vec<(usize, Action)>)> {
        let me = self.me();
        // A stellarator inspected shows its dial pad (task 235), to any player.
        if let Some(ring) = self.dialing_ring(world) {
            return Some(self.dial_pad(world, ring));
        }
        // An ascended player commands nothing material: it may descend (task 76), bring moons
        // and asteroids to life and paint the planets it brought to life (task 77). Its avatar
        // selected, it commands the avatar as a unit (task 232).
        let avatar_selected = world
            .avatar(me)
            .is_some_and(|a| self.selection.contains(&a));
        if world.is_ascended(me) && !avatar_selected {
            let families = self.brush_families(world);
            let brushes = self.brush_pages(world);
            let tabs = [!brushes.is_empty(), true, false, false];
            let tab = if tabs[self.tab.index()] {
                self.tab
            } else {
                PaletteTab::Order
            };
            let mut palette = HudPalette {
                tab,
                tabs,
                pages: 1,
                ..HudPalette::default()
            };
            palette.tab_notes[0] = match self.paint_refusal(world) {
                Some(why) => why,
                None => {
                    "The brushes: paint this planet's land, water, heights, biomes and deposits"
                        .into()
                }
            };
            let actions: Vec<(usize, Action)> = if tab == PaletteTab::Build {
                let count = brushes.len().max(1);
                let page = self.page.unwrap_or(0).min(count - 1);
                let (family, entries) = brushes.get(page).cloned().unwrap_or_default();
                palette.pages = count;
                palette.page = page;
                palette.page_name = families
                    .get(family)
                    .map_or("", |(f, _)| family_names(*f).0)
                    .to_owned();
                // Every family stays in sight beside the grid, the shown one framed.
                palette.groups = families
                    .iter()
                    .enumerate()
                    .map(|(n, (f, ids))| rom_render::HudPaletteGroup {
                        icon: family_icon(*f).into(),
                        name: family_names(*f).0.into(),
                        count: ids.len(),
                        current: n == family,
                        armed: self.brush.is_some_and(|b| ids.contains(&b)),
                        note: ids
                            .iter()
                            .filter(|id| brush_size(world.rules(), **id) == 1)
                            .map(|id| world.rules().def(*id).name.as_str())
                            .collect::<Vec<_>>()
                            .join(", "),
                    })
                    .collect();
                // Beside the brushes, in the last slot of every page (task 258).
                entries
                    .into_iter()
                    .map(|(s, d)| (s, Action::Brush(d)))
                    .chain([(REGENERATE_SLOT, Action::Regenerate)])
                    .collect()
            } else if world.side(me) == Some(rom_sim::Side::Good) {
                // The powers of the good (task 233).
                vec![
                    (0, Action::Descend),
                    (1, Action::BringLife),
                    (2, Action::CreateBody),
                    (3, Action::CreateStar),
                    (4, Action::PlaceStellarator),
                ]
            } else if world.side(me) == Some(rom_sim::Side::Evil) {
                // The powers of the evil (task 234).
                vec![
                    (0, Action::Descend),
                    (1, Action::DestroyCity),
                    (2, Action::DestroyPlanet),
                    (3, Action::DestroyStar),
                ]
            } else {
                vec![(0, Action::Descend), (1, Action::BringLife)]
            };
            palette.buttons = actions
                .iter()
                .map(|(slot, action)| self.button(world, world.rules(), *slot, *action, &[]))
                .collect();
            return Some((palette, actions));
        }
        let own = self.own_selected(world);
        if own.is_empty() {
            return None;
        }
        let rules = world.rules();
        let player = world.players().find(|p| p.id == me)?;
        let sources = player.active_sources();
        let owned = world.owned_types(me);
        let first_with = |pick: &dyn Fn(&Entity, &EntityType) -> bool| {
            own.iter()
                .find(|e| pick(e, &rules.entity_types[&e.type_id]))
                .map(|e| e.type_id)
        };
        let builder = first_with(&|_, et| et.builder.is_some());
        let producer = first_with(&|e, et| et.producer.is_some() && e.build_progress.is_none());
        let rows = |type_id: Option<DefId>, mode: ProductionMode| -> Vec<PageRows> {
            let Some(type_id) = type_id else {
                return Vec::new();
            };
            // A producer whose research includes track or age rows shows them as a grid.
            let grid = mode == ProductionMode::Research
                && rules
                    .production
                    .get(&type_id)
                    .into_iter()
                    .flatten()
                    .any(|r| r.mode == mode && is_grid_tech(rules, r.product_def_id));
            let packed =
                mode == ProductionMode::Train || (mode == ProductionMode::Research && !grid);
            let mut by_page: BTreeMap<String, Vec<&rom_rules::Production>> = BTreeMap::new();
            for row in rules.production.get(&type_id).into_iter().flatten() {
                if row.mode != mode {
                    continue;
                }
                let def = row.product_def_id;
                if mode == ProductionMode::Train
                    && (!rules.is_available(def, player.faction)
                        || rules.is_obsolete(def, &sources, &owned)
                        || (!rules.is_unlocked(def, &sources, &owned)
                            && rules.entity_types[&def].upgrades_from_id.is_some()))
                {
                    continue;
                }
                if mode == ProductionMode::Construct && rules.is_superseded_building(def, &sources)
                {
                    continue;
                }
                if mode == ProductionMode::Research
                    && !(grid && is_grid_tech(rules, def))
                    && !crate::hud::next_research(world, me, def)
                {
                    continue;
                }
                // Research outside the grid and every train row share one packed list (task 180).
                let page = if packed {
                    String::new()
                } else {
                    row.ui_page.clone()
                };
                by_page.entry(page).or_default().push(row);
            }
            let mut pages = Vec::new();
            for (name, mut rows) in by_page {
                rows.sort_by_key(|r| (r.ui_row, r.ui_col, r.product_def_id));
                if mode == ProductionMode::Train {
                    // The data's pages in their order, then (a stable sort) row, column and id;
                    // no slot is kept for a unit hidden as obsolete or not yet unlocked.
                    rows.sort_by(|a, b| a.ui_page.cmp(&b.ui_page));
                    pages.extend(pack(&rows, "Train", "Train"));
                    continue;
                }
                if mode == ProductionMode::Construct {
                    // Each build page keeps its name and packs its shown buildings from slot 0;
                    // a superseded building leaves no hole (task 180).
                    pages.extend(pack(&rows, &name, &name));
                    continue;
                }
                if mode == ProductionMode::Research && !grid {
                    rows.sort_by_key(|r| {
                        let tech = &rules.techs[&r.product_def_id];
                        let priority = match tech.kind {
                            rom_rules::TechKind::Track => 0,
                            rom_rules::TechKind::Age => 1,
                            _ => 2,
                        };
                        (
                            priority,
                            &tech.track,
                            tech.level,
                            r.ui_row,
                            r.ui_col,
                            r.product_def_id,
                        )
                    });
                    pages.extend(pack(&rows, "", "Research"));
                    continue;
                }
                let mut slots: Vec<Vec<Option<DefId>>> = Vec::new();
                let mut spill: Vec<DefId> = Vec::new();
                let mut first: Vec<Option<DefId>> = vec![None; 15];
                for row in &rows {
                    let wanted = (0..5).contains(&row.ui_col) && (0..3).contains(&row.ui_row);
                    let slot = row.ui_row as usize * 5 + row.ui_col as usize;
                    if wanted && first[slot].is_none() {
                        first[slot] = Some(row.product_def_id);
                    } else {
                        spill.push(row.product_def_id);
                    }
                }
                slots.push(first);
                for def in spill {
                    let free = slots
                        .iter_mut()
                        .find_map(|page| page.iter_mut().find(|s| s.is_none()));
                    match free {
                        Some(slot) => *slot = Some(def),
                        None => {
                            let mut page = vec![None; 15];
                            page[0] = Some(def);
                            slots.push(page);
                        }
                    }
                }
                for (n, page) in slots.into_iter().enumerate() {
                    let label = if n == 0 {
                        name.clone()
                    } else {
                        format!("{name} {}", n + 1)
                    };
                    pages.push((
                        label,
                        page.into_iter()
                            .enumerate()
                            .filter_map(|(slot, def)| def.map(|d| (slot, d)))
                            .collect(),
                    ));
                }
            }
            if grid {
                // Grid pages come first, from the lowest level to the highest.
                pages.sort_by_key(|(name, entries): &PageRows| {
                    let level = entries
                        .iter()
                        .filter(|(_, d)| is_grid_tech(rules, *d))
                        .map(|(_, d)| rules.techs[d].level)
                        .min();
                    (level.is_none(), level, name.clone())
                });
            }
            pages
        };
        let build_pages = rows(builder, ProductionMode::Construct);
        let train_pages = rows(producer, ProductionMode::Train);
        let research_pages = rows(producer, ProductionMode::Research);
        let armed_mover = own.iter().any(|e| {
            let et = &rules.entity_types[&e.type_id];
            et.movement.is_some() && !et.weapons.is_empty()
        });
        let can_move = own
            .iter()
            .any(|e| rules.entity_types[&e.type_id].movement.is_some());
        let has_workers = own
            .iter()
            .any(|e| e.owner == me && !world.occupants(e.id).is_empty());
        let has_colony = own
            .iter()
            .any(|e| e.owner == me && world.is_colony_type(e.type_id));
        // Markets alone: their orders are the trades (task 107).
        let markets = !own.is_empty()
            && own
                .iter()
                .all(|e| e.owner == me && world.market_currency(e.id).is_some());
        let deletable = self.deletable(world);
        // A building in the air is given its orders there (task 170).
        let flying = own.iter().any(|e| e.owner == me && world.airborne(e.id));
        let liftable = own
            .iter()
            .any(|e| e.owner == me && lifts_building(world, e));
        let orders = can_move || has_workers || has_colony || markets || flying;
        // A selected own city that is not the capital can be made the capital (task 221).
        let capital_city = crate::capital_view::move_candidate(world, me, &own);
        // Delete (task 142) opens the Order tab of any selection, but a building whose only
        // orders are Delete, Lift off and Make capital still opens on its own pages unless the
        // person chose Order.
        let delete_only = !orders && (!deletable.is_empty() || liftable || capital_city.is_some());
        let tabs = [
            !build_pages.is_empty(),
            orders || delete_only,
            !train_pages.is_empty(),
            !research_pages.is_empty(),
        ];
        let confirming = self
            .delete_confirm
            .as_ref()
            .filter(|(asked, _)| *asked == deletable)
            .map(|(_, slot)| *slot);
        let open = |t: PaletteTab| tabs[t.index()] && !(t == PaletteTab::Order && delete_only);
        let tab = if confirming.is_some() {
            PaletteTab::Order
        } else if tabs[self.tab.index()] && (open(self.tab) || self.order_chosen) {
            self.tab
        } else {
            PaletteTab::ALL
                .into_iter()
                .find(|t| open(*t))
                .unwrap_or(if delete_only {
                    PaletteTab::Order
                } else {
                    PaletteTab::default()
                })
        };
        let mut palette = HudPalette {
            tab,
            tabs,
            pages: 1,
            ..HudPalette::default()
        };
        // Movers have a second page of orders: their formations (task 143).
        let offered_formations = formations::offered(rules);
        let formation_page = if tab == PaletteTab::Order
            && confirming.is_none()
            && can_move
            && !offered_formations.is_empty()
        {
            palette.pages = 2;
            palette.page = self.page.unwrap_or(0).min(1);
            palette.page_name = if palette.page == 1 {
                "Formation".into()
            } else {
                "Orders".into()
            };
            palette.page == 1
        } else {
            false
        };
        let mut actions: Vec<(usize, Action)> = Vec::new();
        let research_default = library_default_page(rules, player.age, &research_pages);
        let production = |pages: &[PageRows],
                          make: fn(DefId) -> Action,
                          default: usize|
         -> (usize, usize, String, Vec<(usize, Action)>) {
            let count = pages.len().max(1);
            let page = self.page.unwrap_or(default).min(count - 1);
            let (name, entries) = pages.get(page).cloned().unwrap_or_default();
            (
                count,
                page,
                name,
                entries.into_iter().map(|(s, d)| (s, make(d))).collect(),
            )
        };
        match tab {
            PaletteTab::Build | PaletteTab::Train | PaletteTab::Research => {
                let (pages, make, default): (&[PageRows], fn(DefId) -> Action, usize) = match tab {
                    PaletteTab::Build => (&build_pages, Action::Construct, 0),
                    PaletteTab::Train => (&train_pages, Action::Train, 0),
                    _ => (&research_pages, Action::Research, research_default),
                };
                let (count, page, name, entries) = production(pages, make, default);
                palette.pages = count;
                palette.page = page;
                palette.page_name = name;
                actions = entries;
            }
            PaletteTab::Order if formation_page => {
                for (slot, formation) in offered_formations.into_iter().enumerate().take(15) {
                    actions.push((slot, Action::Formation(formation)));
                }
            }
            PaletteTab::Order if confirming.is_some() => {
                // "Delete?" takes the card: yes where Delete was, no beside it.
                let yes = confirming.unwrap_or(DELETE_SLOT);
                actions.push((yes, Action::DeleteYes));
                actions.push((yes.saturating_sub(1), Action::DeleteNo));
            }
            PaletteTab::Order => {
                actions.push((0, Action::Stop));
                if has_workers {
                    actions.push((3, Action::Release));
                }
                if has_colony {
                    actions.push((7, Action::Governor));
                }
                if markets {
                    let resources = world.tradeable_resources(me);
                    for (n, resource) in resources.into_iter().take(5).enumerate() {
                        actions.push((5 + n, Action::Buy(resource)));
                        actions.push((10 + n, Action::Sell(resource)));
                    }
                }
                if own.iter().any(|e| !world.passengers(e.id).is_empty()) {
                    actions.push((4, Action::Unload));
                }
                if liftable
                    || own
                        .iter()
                        .any(|e| world.is_landed(e.id) || climbs(world, e) || takes_off(world, e))
                {
                    actions.push((5, Action::Lift));
                }
                if flying
                    || own
                        .iter()
                        .any(|e| lands(world, e) || can_land_aircraft(world, e))
                {
                    actions.push((6, Action::Land));
                }
                // A building in orbit (task 170b) does not patrol.
                if armed_mover
                    || own
                        .iter()
                        .any(|e| world.orbit(e.id).is_some() && !world.airborne(e.id))
                {
                    actions.push((7, Action::Patrol));
                }
                if own
                    .iter()
                    .any(|e| e.owner == me && runs_routes(world, e.type_id))
                {
                    actions.push((8, Action::TradeRoute));
                }
                if own.iter().any(|e| {
                    in_space(world, e)
                        && rules.entity_types[&e.type_id].movement.is_some()
                        && !world.is_craft_type(e.type_id)
                        && !world.is_orbit_bound(e.type_id)
                }) {
                    actions.push((2, Action::Orbit));
                    actions.push((3, Action::Travel));
                }
                if armed_mover {
                    actions.push((1, Action::AttackMove));
                    let stances = rules.stances.values().filter(|s| {
                        s.family == StanceFamily::Combat
                            && STANCE_BEHAVIORS.contains(&s.behavior.as_str())
                    });
                    let mut ordered: Vec<_> = stances.collect();
                    ordered.sort_by_key(|s| {
                        (
                            STANCE_BEHAVIORS
                                .iter()
                                .position(|b| *b == s.behavior)
                                .unwrap_or(usize::MAX),
                            s.id,
                        )
                    });
                    for (n, stance) in ordered.into_iter().enumerate() {
                        actions.push((10 + n, Action::Stance(stance.id)));
                    }
                }
                let free = |actions: &[(usize, Action)], slot: usize| {
                    actions.iter().all(|(s, _)| *s != slot)
                };
                if own.iter().any(|e| world.attacks_ground(e.type_id))
                    && free(&actions, GROUND_SLOT)
                {
                    actions.push((GROUND_SLOT, Action::AttackGround));
                }
                // Jump and drop (task 169), before the militia and Delete take free slots.
                if !self.jumpers(world).is_empty()
                    && let Some(slot) = JUMP_SLOTS.into_iter().find(|s| free(&actions, *s))
                {
                    actions.push((slot, Action::Jump));
                }
                if !self.droppers(world).is_empty()
                    && let Some(slot) = DROP_SLOTS.into_iter().find(|s| free(&actions, *s))
                {
                    actions.push((slot, Action::Drop));
                }
                // Call up and stand down (task 141), before Delete takes the last free slot.
                for (action, kind, slots) in [
                    (Action::CallUp, rom_sim::CALL_UP, CALL_UP_SLOTS),
                    (Action::StandDown, rom_sim::STAND_DOWN, STAND_DOWN_SLOTS),
                ] {
                    if !self.militia_units(world, kind).is_empty()
                        && let Some(slot) = slots.into_iter().find(|s| free(&actions, *s))
                    {
                        actions.push((slot, action));
                    }
                }
                if let Some(city) = capital_city
                    && let Some(slot) = CAPITAL_SLOTS.into_iter().find(|s| free(&actions, *s))
                {
                    actions.push((slot, Action::MakeCapital(city)));
                }
                if !deletable.is_empty()
                    && let Some(slot) = DELETE_SLOTS.into_iter().find(|s| free(&actions, *s))
                {
                    actions.push((slot, Action::Delete));
                }
            }
        }
        for (slot, action) in &actions {
            palette
                .buttons
                .push(self.button(world, rules, *slot, *action, &own));
        }
        Some((palette, actions))
    }

    fn button(
        &self,
        world: &World,
        rules: &Rules,
        slot: usize,
        action: Action,
        own: &[&Entity],
    ) -> HudButton {
        let me = self.me();
        let player = world
            .players()
            .find(|p| p.id == me)
            .expect("the player exists");
        let faction = player.faction;
        let mut button = HudButton {
            slot,
            icon: String::new(),
            model: None,
            mark: rom_render::IconMark::None,
            name: String::new(),
            price: String::new(),
            state: ButtonState::Ready,
            armed: false,
            effects: Vec::new(),
        };
        match action {
            Action::Construct(def) | Action::Train(def) | Action::Research(def) => {
                button.name = rules.display_name(def, faction).to_owned();
                // What it does or is, in plain words (task 160).
                let mut effects =
                    crate::effects::effect_lines(rules, faction, &player.active_sources(), def);
                // A trader, and a research that adds routes, show the routes in use (task 223).
                if rules
                    .entity_type(def)
                    .is_some_and(|_| world.runs_routes(def))
                    || rules
                        .modifiers_from(def)
                        .iter()
                        .any(|m| m.stat_key == "caravan_limit")
                {
                    effects.insert(0, crate::hud::trade_routes_line(world, me));
                }
                button.effects = crate::effects::capped(effects);
                let icon = crate::palette_icons::product_icon(
                    rules,
                    self.models.as_deref(),
                    faction,
                    player.age,
                    def,
                );
                (button.icon, button.model, button.mark) = (icon.art, icon.model, icon.mark);
                let price = world.price(me, def);
                button.price = price
                    .iter()
                    .filter(|(_, amount)| *amount > 0)
                    .map(|(resource, amount)| format!("{amount} {}", rules.def(*resource).name))
                    .collect::<Vec<_>>()
                    .join(", ");
                button.state =
                    crate::hud::button_state(world, me, def, self.research_pending(world, def));
                button.armed = matches!(&self.placement, Some(p) if matches!(action, Action::Construct(d) if d == p.def));
            }
            Action::Stop => {
                button.name = "Stop".into();
                button.icon = "icons/cmd_stop".into();
            }
            Action::AttackGround => {
                button.name = "Attack ground: fire at a point".into();
                button.icon = "icons/cmd_attack_ground".into();
                button.armed = self.ground_pick;
            }
            Action::Jump => {
                // The soonest any selected jumper is ready again.
                let wait = self
                    .jumpers(world)
                    .iter()
                    .map(|id| world.jump_cooldown_left(*id))
                    .min()
                    .unwrap_or(0);
                button.name = if wait > 0 {
                    format!(
                        "Jump: over walls and water to a point (ready in {} s)",
                        wait.div_ceil(u64::from(crate::sim_thread::TICKS_PER_SECOND))
                    )
                } else {
                    "Jump: over walls and water to a point".into()
                };
                button.icon = "icons/cmd_jump".into();
                button.armed = self.jump_pick;
            }
            Action::Drop => {
                button.name = "Drop troops from orbit onto a point below".into();
                button.icon = "icons/cmd_drop".into();
                button.armed = self.drop_pick;
            }
            Action::Delete => {
                button.name = delete_label(world, &self.deletable(world));
                button.icon = "icons/cmd_delete".into();
            }
            Action::DeleteYes => {
                button.name = "Delete? Yes".into();
                button.icon = "icons/cmd_delete".into();
                button.armed = true;
            }
            Action::DeleteNo => {
                button.name = "No, keep it".into();
                button.icon = "icons/cmd_stop".into();
            }
            Action::CallUp | Action::StandDown => {
                let kind = if action == Action::CallUp {
                    rom_sim::CALL_UP
                } else {
                    rom_sim::STAND_DOWN
                };
                let units = self.militia_units(world, kind);
                let ready = units
                    .iter()
                    .find_map(|id| world.militia_change(*id, kind).ok());
                let becomes = ready.map(|t| rules.display_name(t, faction).to_owned());
                let (name, icon) = match (action, becomes) {
                    (Action::CallUp, Some(name)) => {
                        (format!("Call up as militia: {name}"), "icons/pic_shield")
                    }
                    (Action::CallUp, None) => ("Call up as militia".into(), "icons/pic_shield"),
                    (_, Some(name)) => (format!("Stand down: {name} again"), "icons/pic_person"),
                    (_, None) => ("Stand down".into(), "icons/pic_person"),
                };
                (button.name, button.icon) = (name, icon.into());
                if ready.is_none()
                    && let Some(id) = units.first()
                    && let Err(error) = world.militia_change(*id, kind)
                {
                    button.state = ButtonState::Locked {
                        reason: rejection_message(world, me, &error, None),
                    };
                }
            }
            Action::Descend => {
                button.name = "Descend: a city on open land".into();
                button.icon = "icons/cmd_rally".into();
                button.armed = self.descend_pick;
            }
            Action::BringLife => {
                button.name = "Bring life to a moon or asteroid".into();
                button.icon = "icons/life".into();
                button.armed = self.life_pick;
                // Terraforming is for the good (task 233).
                match world.good_progress(me) {
                    Some(g) => {
                        button.price =
                            format!("Terraformed {}/{}", g.terraformed, g.terraform_needed);
                    }
                    None => {
                        button.state = ButtonState::Locked {
                            reason: rejection_message(world, me, &SimError::NotGood, None),
                        };
                    }
                }
            }
            Action::CreateBody | Action::CreateStar => {
                let body = action == Action::CreateBody;
                let (name, icon) = if body {
                    (
                        "Create a planet body on a free orbit",
                        "icons/tech_evolution",
                    )
                } else {
                    ("Create a star on the star map", "icons/tech_ascension")
                };
                (button.name, button.icon) = (name.into(), icon.into());
                button.armed = if body { self.body_pick } else { self.star_pick };
                if let Some(g) = world.good_progress(me) {
                    let (open, ready, count) = if body {
                        (
                            g.bodies_open(),
                            g.body_ready,
                            format!("Brought to life {}/{}", g.created_living, g.create_needed),
                        )
                    } else {
                        (
                            g.stars_open(),
                            g.star_ready,
                            format!("Stars {}/{}", g.stars, g.stars_needed),
                        )
                    };
                    button.price = count;
                    button.effects = vec![if body {
                        "Opens when you have terraformed enough bodies; bring what you create to                          life"
                            .to_owned()
                    } else {
                        "Opens when you have brought enough created bodies to life; the last                          star wins the match"
                            .to_owned()
                    }];
                    if !open {
                        button.state = ButtonState::Locked {
                            reason: power_locked(&g, body),
                        };
                    } else if ready > world.tick() {
                        button.state = ButtonState::Locked {
                            reason: format!(
                                "Ready again in {}",
                                crate::ascension_view::clock(world, ready - world.tick())
                            ),
                        };
                    }
                }
            }
            Action::DestroyCity | Action::DestroyPlanet | Action::DestroyStar => {
                let (name, icon, effect) = match action {
                    Action::DestroyCity => (
                        "Destroy a city of another player",
                        "icons/cmd_attack",
                        "Everything in the city is lost; ruins stay",
                    ),
                    Action::DestroyPlanet => (
                        "Destroy a planet or a resource body",
                        "icons/cmd_attack_ground",
                        "Opens when you have destroyed enough cities; everything on the body is \
                         lost",
                    ),
                    _ => (
                        "Destroy a star system",
                        "icons/tech_ascension",
                        "Opens when you have destroyed enough planets; the last system wins the \
                         match",
                    ),
                };
                (button.name, button.icon) = (name.into(), icon.into());
                button.effects = vec![effect.to_owned()];
                button.armed = self.ruin_pick == Some(action);
                if let Some(g) = world.evil_progress(me) {
                    let (open, ready) = match action {
                        Action::DestroyCity => {
                            button.price = format!("Cities {}/{}", g.cities, g.cities_needed);
                            (true, g.city_ready)
                        }
                        Action::DestroyPlanet => {
                            button.price = format!("Planets {}/{}", g.planets, g.planets_needed);
                            (g.planets_open(), g.planet_ready)
                        }
                        _ => {
                            button.price = format!("Systems {}/{}", g.systems, g.systems_needed);
                            (g.systems_open(), g.system_ready)
                        }
                    };
                    if !open {
                        button.state = ButtonState::Locked {
                            reason: evil_locked(&g),
                        };
                    } else if ready > world.tick() {
                        button.state = ButtonState::Locked {
                            reason: format!(
                                "Ready again in {}",
                                crate::ascension_view::clock(world, ready - world.tick())
                            ),
                        };
                    }
                } else {
                    button.state = ButtonState::Locked {
                        reason: rejection_message(world, me, &SimError::NotEvil, None),
                    };
                }
            }
            Action::Brush(def) => {
                button.name = brush_label(rules, def);
                button.icon = brush_icon(rules, def);
                button.mark = brush_mark(rules, def);
                button.armed = self.brush == Some(def);
            }
            Action::Regenerate => {
                button.name = "Generate at random".into();
                button.icon = "icons/life".into();
                button.effects = vec![
                    "Replace this planet's geography and resources with a new random world. Use \
                     it as often as you like."
                        .to_owned(),
                ];
                let planet = self.view.planet;
                if let Some(n) = world.living(planet).map(|l| l.generations)
                    && n > 0
                {
                    button.price = format!("World {n}");
                }
                if let Err(error) = world.regenerate_check(me, planet) {
                    button.state = ButtonState::Locked {
                        reason: rejection_message(world, me, &error, None),
                    };
                }
            }
            Action::Release => {
                button.name = "Release all workers".into();
                button.icon = "icons/cmd_cancel".into();
            }
            Action::MakeCapital(city) => {
                crate::capital_view::move_button(world, me, city, &mut button);
            }
            Action::PlaceStellarator => {
                button.name = "Place a stellarator".into();
                button.icon = "icons/tech_ascension".into();
                button.armed = self.placement.as_ref().is_some_and(|p| p.power);
                button.effects = vec![
                    "A knotted ring on open land: any player may dial a star system's address \
                     from it and send units through at once"
                        .to_owned(),
                ];
                if let Some(g) = world.good_progress(me)
                    && g.stellarator_ready > world.tick()
                {
                    button.state = ButtonState::Locked {
                        reason: format!(
                            "Ready again in {}",
                            crate::ascension_view::clock(world, g.stellarator_ready - world.tick())
                        ),
                    };
                }
            }
            Action::DialTyped => {
                if let Some(from) = self.foreign {
                    let typed = self.dial_pad.address(from).map(|a| (a, None));
                    crate::stellarator_view::dial_button(world, me, from, typed, &mut button);
                    // What is typed so far, the missing symbols as underscores.
                    let shown = self.dial_pad.shown(from);
                    let mut symbols = [0u8; 3];
                    for (slot, b) in symbols.iter_mut().zip(shown.bytes()) {
                        *slot = b;
                    }
                    button.mark = rom_render::IconMark::Symbols(symbols);
                }
            }
            Action::Redial(address) => {
                if let Some(from) = self.foreign {
                    let system = world
                        .stellarator_book(me)
                        .into_iter()
                        .find(|(a, _)| *a == address)
                        .map(|(_, s)| s);
                    let entry = Some((address, system));
                    crate::stellarator_view::dial_button(world, me, from, entry, &mut button);
                }
            }
            Action::DialSymbol(n) => crate::stellarator_view::symbol_button(n, &mut button),
            Action::DialErase => crate::stellarator_view::erase_button(&mut button),
            Action::CloseLink => {
                if let Some(from) = self.foreign {
                    crate::stellarator_view::close_button(world, me, from, &mut button);
                }
            }
            Action::Buy(resource) | Action::Sell(resource) => {
                trade_button(
                    world,
                    me,
                    &mut button,
                    resource,
                    matches!(action, Action::Buy(_)),
                    own,
                );
            }
            Action::Governor => {
                let running = own
                    .iter()
                    .any(|e| world.is_colony_type(e.type_id) && !world.governor_paused(e.id));
                (button.name, button.icon) = if running {
                    ("Pause governor".into(), "icons/cmd_hold".into())
                } else {
                    ("Resume governor".into(), "icons/cmd_guard".into())
                };
            }
            Action::Unload => {
                // A carrier in orbit launches its craft; anything else sets passengers down.
                let launching = own
                    .iter()
                    .any(|e| world.orbit(e.id).is_some() && world.launches_craft(e.id));
                button.name = if launching { "Launch craft" } else { "Unload" }.into();
                button.icon = "icons/cmd_cancel".into();
            }
            Action::Lift => {
                button.name = if own.iter().any(|e| climbs(world, e)) {
                    "Climb to orbit"
                } else if own.iter().any(|e| takes_off(world, e)) {
                    "Take off"
                } else {
                    "Lift off"
                }
                .into();
                // Issue #181: a craft rising off the ground, not a shield.
                button.icon = "icons/cmd_lift_off".into();
            }
            Action::Land => {
                let landing = self.placement.as_ref().is_some_and(|p| p.landing.is_some());
                button.name = if own.iter().any(|e| world.airborne(e.id)) {
                    "Land: pick where it comes down"
                } else {
                    "Land"
                }
                .into();
                button.icon = "icons/cmd_land".into();
                button.armed = self.land_pick || landing;
            }
            Action::Patrol => {
                button.name = "Patrol".into();
                button.icon = "icons/cmd_attack_move".into();
                button.armed = self.patrol;
            }
            Action::TradeRoute => {
                button.name = "Trade route".into();
                button.icon = "icons/cmd_rally".into();
                button.armed = self.trade_pick;
            }
            Action::Orbit => {
                button.name = "Orbit".into();
                button.icon = "icons/cmd_guard".into();
            }
            Action::Travel => {
                button.name = "Travel".into();
                button.icon = "icons/cmd_attack_move".into();
            }
            Action::AttackMove => {
                button.name = "Attack-move".into();
                button.icon = "icons/cmd_attack_move".into();
                button.armed = self.attack_move;
            }
            Action::Formation(formation) => {
                button.name = formations::label(rules, formation);
                button.icon = formations::icon(rules, formation).into();
                button.armed = self.formation(world) == Some(formation);
            }
            Action::Stance(id) => {
                button.name = rules.def(id).name.clone();
                button.icon = stance_icon(&rules.stances[&id].behavior).into();
                let armed: Vec<_> = own
                    .iter()
                    .filter(|e| {
                        let et = &rules.entity_types[&e.type_id];
                        et.movement.is_some() && !et.weapons.is_empty()
                    })
                    .collect();
                button.armed = !armed.is_empty() && armed.iter().all(|e| e.stance == id);
            }
        }
        button
    }

    fn press_slot(&mut self, world: &mut OrderSink<'_>, slot: usize, shift: bool) {
        let Some((palette, actions)) = self.palette(world) else {
            return;
        };
        let Some((_, action)) = actions.into_iter().find(|(s, _)| *s == slot) else {
            return;
        };
        if let Some(button) = palette.buttons.iter().find(|b| b.slot == slot)
            && !button.state.enabled()
        {
            let reason = button.state.reason();
            self.say(world, reason);
            return;
        }
        let rules = world.rules().clone();
        match action {
            Action::DestroyCity | Action::DestroyPlanet | Action::DestroyStar => {
                self.ruin_pick = if self.ruin_pick == Some(action) {
                    None
                } else {
                    Some(action)
                };
                self.descend_pick = false;
                if self.ruin_pick.is_some() {
                    let text = match action {
                        Action::DestroyCity => "Right-click a city of another player to destroy it",
                        Action::DestroyPlanet => {
                            "Right-click a planet or a resource body in a star system to destroy it"
                        }
                        _ => "Right-click a star system to destroy it",
                    };
                    self.say(world, text);
                }
            }
            Action::CreateBody => {
                self.body_pick = !self.body_pick;
                self.star_pick = false;
                self.life_pick = false;
                if self.body_pick {
                    self.say(
                        world,
                        "Right-click a free orbit in a star system to create a planet body there",
                    );
                }
            }
            Action::CreateStar => {
                self.star_pick = !self.star_pick;
                self.body_pick = false;
                self.life_pick = false;
                if self.star_pick {
                    self.say(
                        world,
                        "Right-click a point of the star cluster clear of every system to create a \
                         star there",
                    );
                }
            }
            Action::BringLife => {
                self.life_pick = !self.life_pick;
                if self.life_pick {
                    self.say(
                        world,
                        "Right-click a moon or asteroid in a star system to bring it to life",
                    );
                }
            }
            Action::Regenerate => self.regenerate(world),
            Action::Brush(def) => {
                self.brush = if self.brush == Some(def) {
                    None
                } else {
                    Some(def)
                };
                if self.brush.is_some() {
                    self.say(
                        world,
                        format!(
                            "{}: click or drag the ground to paint, Escape to stop",
                            rules.def(def).name
                        ),
                    );
                }
            }
            Action::Descend => {
                self.descend_pick = !self.descend_pick;
                self.ruin_pick = None;
                if self.descend_pick {
                    self.say(
                        world,
                        "Click open land of a habitable planet to descend there with a city",
                    );
                }
            }
            Action::Construct(def) => {
                let et = &rules.entity_types[&def];
                self.placement = Some(Placement::new(def, et));
                self.attack_move = false;
                // A wall, a gate or a minefield is dragged (tasks 147b, 165): say how, in the
                // short words the help line keeps showing.
                if lines::line_kind(world, def).is_some()
                    && let Some(hint) = self.armed_hint(world)
                {
                    self.say(world, hint);
                }
            }
            Action::Train(def) | Action::Research(def) => {
                let (kind, count) = if matches!(action, Action::Train(_)) {
                    ("train", if shift { SHIFT_BATCH } else { 1 })
                } else {
                    ("research", 1)
                };
                let Some(type_id) = self.primary_producer(world) else {
                    return;
                };
                let mut executors: Vec<(usize, EntityId)> = self
                    .own_selected(world)
                    .iter()
                    .filter(|e| e.type_id == type_id && e.build_progress.is_none())
                    .map(|e| (e.orders().len(), e.id))
                    .collect();
                for _ in 0..count {
                    executors.sort();
                    let Some((queued, id)) = executors.first().copied() else {
                        break;
                    };
                    if !self.submit(world, id, kind, Some(def), None, None, true) {
                        break;
                    }
                    executors[0] = (queued + 1, id);
                }
            }
            Action::Stop => {
                let ids: Vec<EntityId> = self.own_selected(world).iter().map(|e| e.id).collect();
                for id in ids {
                    self.submit(world, id, "stop", None, None, None, false);
                }
                self.attack_move = false;
            }
            Action::AttackMove => self.attack_move = !self.attack_move,
            Action::AttackGround => {
                self.ground_pick = !self.ground_pick;
                self.jump_pick = false;
                self.drop_pick = false;
                self.patrol = false;
                self.attack_move = false;
                self.trade_pick = false;
                self.land_pick = false;
            }
            Action::Jump | Action::Drop => {
                if action == Action::Jump {
                    self.jump_pick = !self.jump_pick;
                    self.drop_pick = false;
                } else {
                    self.drop_pick = !self.drop_pick;
                    self.jump_pick = false;
                }
                self.ground_pick = false;
                self.patrol = false;
                self.attack_move = false;
                self.trade_pick = false;
                self.land_pick = false;
            }
            Action::Delete => self.delete_selected(world),
            Action::DeleteYes => {
                if let Some((ids, _)) = self.delete_confirm.take() {
                    for id in ids {
                        self.submit(world, id, "delete", None, None, None, false);
                    }
                }
            }
            Action::DeleteNo => self.delete_confirm = None,
            Action::PlaceStellarator => {
                let armed = self.placement.as_ref().is_some_and(|p| p.power);
                self.placement = None;
                if !armed
                    && let Some(et) = world
                        .stellarator_type()
                        .map(|t| world.rules().entity_types[&t].clone())
                {
                    self.placement = Some(Placement::power(&et));
                    self.say(
                        world,
                        "Click open land to place the stellarator · R turns it, its front is \
                         where travellers come out",
                    );
                }
            }
            Action::DialTyped | Action::Redial(_) => {
                let from = self.foreign;
                let address = match action {
                    Action::Redial(address) => Some(address),
                    _ => from.and_then(|f| self.dial_pad.address(f)),
                };
                if let (Some(from), Some(address)) = (from, address) {
                    let me = self.me();
                    let order = crate::stellarator_view::dial_order(me, from, address);
                    if self.send(world, order) {
                        let wait = world.stellarator_dial_ticks();
                        let text = format!(
                            "Dialing {address}: a stellarator there answers in {}, if one is idle",
                            crate::ascension_view::clock(world, wait)
                        );
                        self.say(world, text);
                    }
                }
            }
            Action::DialSymbol(n) => {
                if let Some(ring) = self.foreign {
                    let symbol = crate::stellarator_view::SYMBOLS[n % 36];
                    self.dial_pad.push(ring, char::from(symbol));
                }
            }
            Action::DialErase => {
                if let Some(ring) = self.foreign {
                    self.dial_pad.erase(ring);
                }
            }
            Action::CloseLink => {
                if let Some(from) = self.foreign {
                    let me = self.me();
                    self.send(world, crate::stellarator_view::close_order(me, from));
                }
            }
            Action::MakeCapital(city) => {
                if self.send(world, crate::capital_view::move_order(self.me(), city)) {
                    let wait = crate::ascension_view::clock(world, world.capital_move_ticks());
                    self.say(world, format!("The capital moves here in {wait}"));
                }
            }
            Action::CallUp | Action::StandDown => {
                let kind = if action == Action::CallUp {
                    rom_sim::CALL_UP
                } else {
                    rom_sim::STAND_DOWN
                };
                // Only those that stand inside the borders are ordered; the button says why
                // when none does.
                let ready: Vec<EntityId> = self
                    .militia_units(world, kind)
                    .into_iter()
                    .filter(|id| world.militia_change(*id, kind).is_ok())
                    .collect();
                for id in ready {
                    self.submit(world, id, kind, None, None, None, false);
                }
            }
            Action::Patrol => {
                self.patrol = !self.patrol;
                self.patrol_started = false;
                self.attack_move = false;
                self.ground_pick = false;
                self.jump_pick = false;
                self.drop_pick = false;
                self.trade_pick = false;
                self.land_pick = false;
            }
            Action::TradeRoute => {
                self.trade_pick = !self.trade_pick;
                self.patrol = false;
                self.attack_move = false;
                self.land_pick = false;
            }
            Action::Land
                if self
                    .own_selected(world)
                    .iter()
                    .any(|e| world.airborne(e.id)) =>
            {
                // A building in the air lands where its ghost is put down, turned with R (task
                // 170); pressed again, the ghost goes away.
                if self.placement.as_ref().is_some_and(|p| p.landing.is_some()) {
                    self.placement = None;
                    return;
                }
                let building = self
                    .own_selected(world)
                    .into_iter()
                    .find(|e| world.airborne(e.id))
                    .map(|e| (e.id, e.type_id, e.facing));
                if let Some((id, type_id, facing)) = building {
                    let et = &rules.entity_types[&type_id];
                    self.placement = Some(Placement::landing(id, et, facing));
                    self.attack_move = false;
                    self.patrol = false;
                    self.land_pick = false;
                }
            }
            Action::Land => {
                // Aircraft land where the next click says; pressed again, where they are.
                if self
                    .own_selected(world)
                    .iter()
                    .any(|e| can_land_aircraft(world, e))
                {
                    if self.land_pick {
                        self.land_aircraft(world, None, false);
                    } else {
                        self.land_pick = true;
                        self.patrol = false;
                        self.attack_move = false;
                        self.trade_pick = false;
                    }
                }
                let ids: Vec<EntityId> = self
                    .own_selected(world)
                    .iter()
                    .filter(|e| lands(world, e))
                    .map(|e| e.id)
                    .collect();
                for id in ids {
                    let Some(below) = world.orbit(id).map(|o| o.pos) else {
                        continue;
                    };
                    // Straight down onto the point below, or a clear refusal.
                    let problem = (!world.is_craft_type(world.entity(id).expect("own").type_id))
                        .then(|| world.landing_problem(id, below))
                        .flatten();
                    match problem {
                        Some(reason) => self.say(world, format!("Cannot land: {reason}")),
                        None => {
                            self.submit(world, id, "land", None, None, Some(below), false);
                        }
                    }
                }
            }
            Action::Governor => {
                let colonies: Vec<(EntityId, bool)> = self
                    .own_selected(world)
                    .iter()
                    .filter(|e| world.is_colony_type(e.type_id))
                    .map(|e| (e.id, world.governor_paused(e.id)))
                    .collect();
                // Any running governor pauses them all; when all are paused they resume.
                let kind = if colonies.iter().any(|(_, paused)| !paused) {
                    "pause_governor"
                } else {
                    "resume_governor"
                };
                for (colony, _) in colonies {
                    self.submit(world, colony, kind, None, None, None, false);
                }
            }
            Action::Buy(resource) | Action::Sell(resource) => {
                let kind = if matches!(action, Action::Buy(_)) {
                    "buy"
                } else {
                    "sell"
                };
                let market = self
                    .own_selected(world)
                    .iter()
                    .find(|e| e.build_progress.is_none() && world.market_currency(e.id).is_some())
                    .map(|e| e.id);
                let Some(market) = market else {
                    self.say(world, "The market is not finished yet");
                    return;
                };
                for _ in 0..if shift { SHIFT_BATCH } else { 1 } {
                    if !self.submit(world, market, kind, Some(resource), None, None, false) {
                        break;
                    }
                }
            }
            Action::Release => {
                let sites: Vec<EntityId> = self
                    .own_selected(world)
                    .iter()
                    .filter(|e| !world.occupants(e.id).is_empty())
                    .map(|e| e.id)
                    .collect();
                for site in sites {
                    let workers = world.occupants(site);
                    if !self.submit(world, site, "release", None, None, None, false) {
                        continue;
                    }
                    // With a rally point they walk to it; without one they stand beside the door.
                    let rally = world.rally(site).and_then(|r| match r {
                        rom_sim::Rally::Point(pos) => Some(pos),
                        rom_sim::Rally::Entity(id) => world.entity(id).map(|e| e.pos),
                    });
                    if let Some(rally) = rally {
                        for worker in workers {
                            self.submit(world, worker, "move", None, None, Some(rally), false);
                        }
                    }
                }
            }
            Action::Orbit => self.orbit_nearest(world),
            Action::Travel => self.travel_on(world),
            Action::Unload => self.unload_selected(world),
            Action::Lift => {
                let ids: Vec<(EntityId, bool)> = self
                    .own_selected(world)
                    .iter()
                    .filter(|e| {
                        world.is_landed(e.id)
                            || climbs(world, e)
                            || takes_off(world, e)
                            || lifts_building(world, e)
                    })
                    .map(|e| (e.id, lifts_building(world, e)))
                    .collect();
                for (id, building) in ids {
                    // A building lifts off with its queue paused (task 170).
                    let kind = if building { "lift_off" } else { "lift" };
                    self.submit(world, id, kind, None, None, None, false);
                }
            }
            Action::Formation(formation) => self.pick_formation(world, formation),
            Action::Stance(stance) => {
                let ids: Vec<EntityId> = self
                    .own_selected(world)
                    .iter()
                    .filter(|e| {
                        let et = &rules.entity_types[&e.type_id];
                        et.movement.is_some() && !et.weapons.is_empty()
                    })
                    .map(|e| e.id)
                    .collect();
                // An order like any other (task 85): a follower sees it in the journal.
                for id in ids {
                    self.submit(world, id, "stance", Some(stance), None, None, false);
                }
            }
        }
    }

    fn primary_producer(&self, world: &World) -> Option<DefId> {
        let rules = world.rules();
        self.own_selected(world)
            .iter()
            .find(|e| {
                e.build_progress.is_none() && rules.entity_types[&e.type_id].producer.is_some()
            })
            .map(|e| e.type_id)
    }

    /// Cancels queue row `index` of the single selected producer. The simulation cancels a
    /// whole queue at once (refunding each order), so the other entries are ordered again on
    /// the next tick.
    fn cancel_queued(&mut self, world: &mut OrderSink<'_>, index: usize) {
        let me = self.me();
        let [id] = self.selection.as_slice() else {
            return;
        };
        let id = *id;
        let Some(entity) = self.mine(world, id) else {
            return;
        };
        let queued: Vec<&rom_sim::Order> = entity
            .orders()
            .iter()
            .filter(|o| matches!(o.kind.as_str(), "train" | "research"))
            .collect();
        if index >= queued.len() {
            return;
        }
        let keep: Vec<Command> = queued
            .iter()
            .enumerate()
            .filter(|(n, _)| *n != index)
            .map(|(_, o)| Command {
                player: me,
                executor: id,
                kind: o.kind.clone(),
                subject: o.subject,
                target_entity: None,
                target_pos: None,
                queue: true,
                text: None,
                facing: None,
            })
            .collect();
        if self.submit(world, id, "stop", None, None, None, false) && !keep.is_empty() {
            self.requeue.push(Requeue {
                after_tick: world.tick(),
                commands: keep,
            });
        }
    }

    // ----- placement -----------------------------------------------------------------------

    /// Where the armed building would stand with the pointer at `at`, and its facing: on whole
    /// tiles with its footprint turned to the player's turn, or, for a gate pointed at an own
    /// wall of its line, on that wall's tile along the wall (task 165).
    fn aim(&self, world: &World, at: Pos) -> Option<(Pos, Option<u16>)> {
        let p = self.placement.as_ref()?;
        if p.built()
            && let Some((centre, facing)) = world.gate_in_line(self.me(), p.def, at)
        {
            return Some((centre, Some(facing)));
        }
        let (w, h) = rom_sim::turned_size(p.footprint.0, p.footprint.1, p.facing, p.line_piece);
        Some((
            Pos {
                x: snap(at.x, w),
                y: snap(at.y, h),
                ..at
            },
            None,
        ))
    }

    fn hover(&mut self, world: &World, at: Pos) {
        let Some((centre, wall)) = self.aim(world, at) else {
            return;
        };
        let Some(p) = &mut self.placement else {
            return;
        };
        p.pointer = Some(at);
        if p.centre != Some(centre) || p.wall != wall {
            p.centre = Some(centre);
            p.wall = wall;
            p.dirty = true;
        }
        self.refresh_placement(world);
    }

    /// Whether the armed building turns with R and Ctrl with the wheel: every building but the
    /// line tools, whose drag sets their direction (task 165).
    fn turnable(&self, world: &World) -> bool {
        self.placement.as_ref().is_some_and(|p| {
            !matches!(
                lines::line_kind(world, p.def),
                Some(lines::LineKind::Segments | lines::LineKind::Mines)
            )
        })
    }

    /// Turns the armed building by `steps` × 45°, clockwise for positive steps (task 165), and
    /// checks it again where it stands; false when nothing armed turns.
    fn turn_placement(&mut self, world: &World, steps: i32) -> bool {
        if !self.turnable(world) {
            return false;
        }
        let Some(p) = &mut self.placement else {
            return false;
        };
        p.facing = (i32::from(p.facing) + 45 * steps).rem_euclid(360) as u16;
        p.checked = None;
        p.dirty = true;
        if let Some(at) = p.pointer {
            // The turned footprint snaps to the tiles anew.
            p.centre = None;
            self.hover(world, at);
        } else {
            self.refresh_placement(world);
        }
        true
    }

    /// The short instruction kept on screen while a tool is armed (task 165).
    fn armed_hint(&self, world: &World) -> Option<&'static str> {
        let p = self.placement.as_ref()?;
        let dragging = self.line.is_some();
        Some(match lines::line_kind(world, p.def) {
            Some(lines::LineKind::Segments) if dragging => {
                "Press G to drop a gate · release to build"
            }
            Some(lines::LineKind::Segments) => "Drag to build the wall · Esc stops",
            Some(lines::LineKind::Mines) if dragging => "Release to lay the mines · Esc stops",
            Some(lines::LineKind::Mines) => "Drag to lay mines · Esc stops",
            Some(lines::LineKind::Gates) => {
                "Drag to lay gates · R turns · click a wall to put one in"
            }
            None if p.landing.is_some() => "Click where it lands · R turns it",
            None => "R turns it",
        })
    }

    /// Whether a selected builder of `def` stands on the body of `centre`, so it can walk there.
    fn builder_can_reach(&self, world: &World, def: DefId, centre: Pos) -> bool {
        let rules = world.rules();
        self.own_selected(world).iter().any(|e| {
            e.build_progress.is_none()
                && e.pos.body == centre.body
                && rules
                    .production
                    .get(&e.type_id)
                    .into_iter()
                    .flatten()
                    .any(|row| row.mode == ProductionMode::Construct && row.product_def_id == def)
        })
    }

    fn refresh_placement(&mut self, world: &World) {
        let me = self.me();
        let reachable = self
            .placement
            .as_ref()
            .filter(|p| p.built())
            .and_then(|p| p.centre.map(|c| self.builder_can_reach(world, p.def, c)));
        let Some(p) = &mut self.placement else {
            return;
        };
        let age = world.players().find(|p| p.id == me).map(|p| p.age);
        let age_changed = p.checked_age != age;
        let due = age_changed
            || p.checked
                .is_none_or(|at| world.tick() >= at + PLACEMENT_CHECK_TICKS);
        if let (true, true, Some(centre)) = (p.dirty || age_changed, due, p.centre) {
            let facing = p.shown_facing();
            let result = ghost_check(world, me, p, centre, facing).and_then(|()| {
                // A site no selected builder can walk to (another planet) is refused too.
                if reachable == Some(false) {
                    Err(SimError::OtherBody)
                } else {
                    Ok(())
                }
            });
            p.valid = Some(result.is_ok());
            p.dirty = false;
            p.checked = Some(world.tick());
            p.checked_age = age;
        }
    }

    fn place(&mut self, world: &mut OrderSink<'_>, at: Pos, shift: bool) {
        let Some(p) = self.placement.clone() else {
            return;
        };
        let Some((centre, wall)) = self.aim(world, at) else {
            return;
        };
        // A building in the air flies there and lands (task 170).
        if let Some(building) = p.landing {
            let command = Command {
                player: self.me(),
                executor: building,
                kind: "touch_down".into(),
                subject: None,
                target_entity: None,
                target_pos: Some(centre),
                queue: false,
                text: None,
                facing: Some(p.facing),
            };
            if self.send(world, command) {
                self.marker(world, centre, MarkerKind::Move);
                self.placement = None;
            } else if let Some(active) = &mut self.placement {
                active.valid = Some(false);
            }
            return;
        }
        // A stellarator stands where the good places it (task 235).
        if p.power {
            let command = crate::stellarator_view::place_order(self.me(), centre, p.facing);
            if self.send(world, command) {
                self.placement = None;
            } else if let Some(active) = &mut self.placement {
                active.valid = Some(false);
            }
            return;
        }
        let facing = wall.unwrap_or(p.facing);
        let rules = world.rules().clone();
        let mut builders: Vec<(bool, u64, EntityId)> = self
            .own_selected(world)
            .iter()
            .filter(|e| e.build_progress.is_none())
            .filter(|e| {
                rules
                    .production
                    .get(&e.type_id)
                    .into_iter()
                    .flatten()
                    .any(|row| row.mode == ProductionMode::Construct && row.product_def_id == p.def)
            })
            .map(|e| {
                (
                    e.pos.body == centre.body,
                    distance(world, e.pos, centre),
                    e.id,
                )
            })
            .collect();
        if builders.is_empty() {
            self.say(world, "No selected builder can build this");
            self.cues.push(crate::sound::UiCue::Refused);
            return;
        }
        // Builders on another body cannot walk to the site.
        builders.retain(|(same_body, _, _)| *same_body);
        let mut builders: Vec<(u64, EntityId)> =
            builders.into_iter().map(|(_, d, id)| (d, id)).collect();
        builders.sort();
        let Some(&(_, first)) = builders.first() else {
            self.say(
                world,
                rejection_message(world, self.me(), &SimError::OtherBody, None),
            );
            if let Some(active) = &mut self.placement {
                active.valid = Some(false);
            }
            return;
        };
        // The order carries the building's facing (task 165).
        let site = rom_sim::LineSite {
            subject: p.def,
            pos: centre,
            facing,
            check: Ok(()),
        };
        if !self.submit_construct(world, first, &site, shift, true) {
            if let Some(active) = &mut self.placement {
                active.valid = Some(false);
            }
            return;
        }
        if builders.len() > 1 {
            self.helpers.push(Helpers {
                pos: centre,
                def: p.def,
                builders: builders.iter().skip(1).map(|(_, id)| *id).collect(),
                tries: 0,
            });
        }
        self.marker(world, centre, MarkerKind::Move);
        if shift {
            if let Some(active) = &mut self.placement {
                active.dirty = true;
                active.checked = None;
            }
        } else {
            self.placement = None;
        }
    }

    // ----- ticking -------------------------------------------------------------------------

    /// Housekeeping after each simulation step: drop dead entities, send queued helpers and
    /// re-queued orders, follow rally points, refresh the placement check.
    #[cfg(test)]
    pub fn after_step(&mut self, world: &mut World) {
        self.after_step_with(&mut OrderSink::Lead(world));
    }

    /// [`Controller::after_step`]; the orders it gives go into `world`, the order sink.
    pub fn after_step_with(&mut self, world: &mut OrderSink<'_>) {
        let me = self.me();
        self.update_wealth(world);
        let alive = |id: &EntityId| present(world, *id).is_some();
        self.selection.retain(|id| alive(id));
        for group in &mut self.groups {
            group.retain(|id| alive(id));
        }
        if self.foreign.is_some_and(|id| present(world, id).is_none()) {
            self.foreign = None;
        }
        let tick = world.tick();
        // A research stays pending until its order is in the world (standalone: one tick).
        let window = self.pending_ticks;
        let ordered: BTreeSet<DefId> = if window == 0 || self.pending_research.is_empty() {
            BTreeSet::new()
        } else {
            world
                .entities()
                .filter(|e| e.owner == me)
                .flat_map(|e| e.orders())
                .filter(|o| o.kind == "research")
                .filter_map(|o| o.subject)
                .collect()
        };
        self.pending_research
            .retain(|def, at| tick.saturating_sub(*at) <= window && !ordered.contains(def));
        self.markers
            .retain(|m| tick.saturating_sub(m.tick) <= MARKER_TICKS);
        let due: Vec<Requeue> = {
            let (due, later) = std::mem::take(&mut self.requeue)
                .into_iter()
                .partition(|r| tick > r.after_tick);
            self.requeue = later;
            due
        };
        for requeue in due {
            for command in requeue.commands {
                if world.submit(command).is_err() {
                    self.message = Some(("The order could not be restored".into(), tick));
                    self.message_life = MESSAGE_TICKS;
                }
            }
        }
        let helpers = std::mem::take(&mut self.helpers);
        for mut job in helpers {
            let site = world
                .entities()
                .find(|e| {
                    e.owner == me
                        && e.type_id == job.def
                        && e.pos == job.pos
                        && e.build_progress.is_some()
                })
                .map(|e| e.id);
            match site {
                Some(site) => {
                    for builder in job.builders {
                        if world.entity(builder).is_some() {
                            self.submit(world, builder, "repair", None, Some(site), None, false);
                        }
                    }
                }
                None => {
                    job.tries += 1;
                    if job.tries < self.helper_tries {
                        self.helpers.push(job);
                    }
                }
            }
        }
        self.refresh_placement(world);
    }

    fn update_wealth(&mut self, world: &World) {
        let me = self.me();
        let live: BTreeSet<_> = world
            .entities()
            .filter(|e| e.owner == me)
            .flat_map(|e| e.orders())
            .map(|o| o.id)
            .collect();
        self.blocked_notices.retain(|id| live.contains(id));
        for order in world
            .entities()
            .filter(|e| e.owner == me)
            .flat_map(|e| e.orders())
        {
            if matches!(&order.status, rom_sim::OrderStatus::Blocked(reason) if reason == "no keeper")
                && self.blocked_notices.insert(order.id)
            {
                self.say(world, "No temple with room for the relic");
            }
        }
        let mut next = BTreeMap::new();
        for route in world.trade_routes(me) {
            let Some((unit, home)) = world.entity(route.trader).zip(world.entity(route.home))
            else {
                continue;
            };
            let order = unit
                .orders()
                .iter()
                .find(|o| o.kind == "trade")
                .map(|o| o.id);
            let previous = self
                .routes
                .get(&route.trader)
                .filter(|r| r.home == route.home && r.target == route.target && r.order == order);
            let mut to_target = previous.is_some_and(|r| r.to_target);
            if unit
                .orders()
                .front()
                .is_some_and(|o| Some(o.id) == order && o.kind == "trade")
            {
                let destination = if to_target {
                    world.entity(route.target)
                } else {
                    Some(home)
                };
                if destination.is_some_and(|city| reached_city(world, unit.pos, city)) {
                    to_target = !to_target;
                }
            }
            next.insert(
                route.trader,
                RouteView {
                    home: route.home,
                    target: route.target,
                    order,
                    to_target,
                },
            );
        }
        for (trader, route) in &self.routes {
            if next.get(trader).is_none_or(|r| r.order != route.order)
                && world.entity(*trader).is_some_and(|e| e.owner == me)
                && [route.home, route.target].iter().any(|id| {
                    world.entity(*id).is_none_or(|e| {
                        Self::is_enemy(world, me, e)
                            || e.neutralised
                            || e.assimilation_until.is_some()
                            || e.build_progress.is_some()
                            || e.hp <= 0
                    })
                })
            {
                self.message = Some(("Trade route ended: city lost".into(), world.tick()));
                self.message_life = MESSAGE_TICKS;
            }
        }
        self.routes = next;
    }

    fn wealth_help(&self, world: &World) -> Option<String> {
        let me = self.me();
        let rules = world.rules();
        let target = self.hovered.and_then(|id| world.entity(id))?;
        let et = &rules.entity_types[&target.type_id];
        let selected = self.own_selected(world);
        if let Some(node) = et
            .node
            .as_ref()
            .filter(|n| n.claim_mode == rom_rules::ClaimMode::Carry)
            && target.container_id.is_none()
            && selected.iter().any(|e| {
                node.claim_tag_id
                    .is_some_and(|tag| rules.has_tag(e.type_id, tag))
            })
        {
            let keeper = rules.entity_types.values().find(|t| t.keeper.is_some())?;
            let faction = world.players().find(|p| p.id == me)?.faction;
            return Some(format!(
                "Carry to a {}",
                rules.display_name(keeper.id, faction).to_lowercase()
            ));
        }
        let trader = selected
            .iter()
            .find(|e| runs_routes(world, e.type_id))
            .copied();
        if let Some(trader) = trader.filter(|_| is_city(world, target)) {
            let income: i64 = world
                .trade_routes(me)
                .filter(|r| {
                    selected.iter().any(|e| e.id == r.trader)
                        && (r.home == target.id || r.target == target.id)
                })
                .map(|r| r.per_trip_income)
                .sum();
            if income > 0 {
                return Some(format!("Trade route: +{income} per trip"));
            }
            return Some(match world.trade_offer(me, trader.id, target.id) {
                Ok(route) => format!(
                    "Trade route to {}: +{} per trip",
                    crate::hud::city_label(world, target.id),
                    route.per_trip_income
                ),
                Err(error) => format!(
                    "No trade route to {}: {}",
                    crate::hud::city_label(world, target.id),
                    Self::trade_refusal(world, me, trader, target, &error)
                ),
            });
        }
        None
    }

    // ----- snapshot ------------------------------------------------------------------------

    /// Adds the selection, palette, queue and overlay data to a HUD snapshot.
    pub fn fill(&self, world: &World, hud: &mut HudSnapshot) {
        let me = self.me();
        let rules = world.rules();
        hud.data_tab = self.data_tab;
        hud.pointer = self.pointer_info(world);
        hud.sides = self.sides(world);
        hud.flashes = self.hud_flashes(world);
        hud.help = self.wealth_help(world).unwrap_or_default();
        // Task 142: the question a delete asks, and the ground pick.
        if let Some((ids, _)) = self
            .delete_confirm
            .as_ref()
            .filter(|(asked, _)| *asked == self.deletable(world))
        {
            hud.help = format!(
                "{}? Yes or Delete again removes it; No or Escape keeps it",
                delete_label(world, ids).replace(" (Del)", "")
            );
        } else if self.ground_pick && !self.ground_attackers(world).is_empty() {
            hud.help =
                "Attack ground: click a point to fire at it until stopped; hold Shift to queue more points"
                    .into();
        } else if self.jump_pick && !self.jumpers(world).is_empty() {
            hud.help = "Jump: click free land; out of range they walk closer first. Shield fields block the jump"
                .into();
        } else if self.drop_pick && !self.droppers(world).is_empty() {
            hud.help = "Drop: click open land you can see on the planet below; the ship moves over it first"
                .into();
        }
        if hud.help.is_empty() && self.trade_pick && !self.selected_traders(world).is_empty() {
            hud.help = self.trade_hint(world);
        }
        if hud.help.is_empty() && world.is_ascended(me) {
            hud.help = self.paint_hint(world).unwrap_or_default();
        }
        hud.trade_targets = self.trade_targets(world);
        let pending: Vec<_> = self
            .pending_research
            .keys()
            .filter(|def| self.research_pending(world, **def))
            .copied()
            .collect();
        hud.overview = crate::hud::research_overview(world, me, &pending);
        let (faction, age) = world
            .players()
            .find(|p| p.id == me)
            .map_or((DefId(0), DefId(0)), |p| (p.faction, p.age));
        let own = self.own_selected(world);
        if hud.help.is_empty()
            && !own.is_empty()
            && own.iter().all(|e| runs_routes(world, e.type_id))
        {
            hud.help = if own.iter().any(|e| world.is_spacecraft_type(e.type_id)) {
                "Trade route, then a city on another planet; paid on each arrival"
            } else {
                "Trade route, then another city; paid on each arrival"
            }
            .into();
        }
        // Aircraft (task 123): where Land puts them down, and how they take off.
        if hud.help.is_empty() && own.iter().any(|e| world.is_aircraft_type(e.type_id)) {
            hud.help = if self.land_pick {
                "Click open ground to land there, or an own airfield to park beside it; press Land again to land where they are"
            } else if own.iter().any(|e| takes_off(world, e)) {
                "Take off sends them up; any move or attack takes off first. Landed they cannot fire"
            } else {
                "Land sets them down on open ground or beside an own airfield (right-click it); landed they cannot fire"
            }
            .into();
        }
        if hud.help.is_empty()
            && !self.view.in_space
            && own.iter().any(|e| {
                !world.airborne(e.id)
                    && world
                        .orbit(e.id)
                        .is_some_and(|o| o.body == self.view.planet)
            })
        {
            hud.help = if own.iter().any(|e| lands(world, e)) {
                "Right-click to move within the orbit; Land comes straight down; troops board on the ground"
            } else {
                "Right-click to move within the orbit; Patrol circles the planet"
            }
            .into();
        }
        if self.patrol && hud.help.is_empty() {
            hud.help = if self.patrol_started {
                "Patrol route: hold Shift and click to add points, a plain click closes the loop"
                    .into()
            } else {
                "Patrol: click a point; hold Shift to add more points and patrol the loop".into()
            };
        }
        // A jump inhibitor says its field's tier and radius, what it does to enemy ships and
        // the research that widens it (tasks 104 and 257).
        if hud.help.is_empty()
            && let Some(help) = own
                .iter()
                .filter(|e| rules.entity_types[&e.type_id].inhibitor.is_some())
                .find_map(|e| crate::inhibitor_view::inhibitor_help(world, e.id))
        {
            hud.help = help;
        }
        // A market says how its prices work (task 107).
        if hud.help.is_empty()
            && !own.is_empty()
            && own.iter().all(|e| world.market_currency(e.id).is_some())
        {
            hud.help = crate::hud::market_help(world, me);
        }
        // A building in the air (task 170) says what it can and cannot do there.
        if hud.help.is_empty() && own.iter().any(|e| world.airborne(e.id)) {
            // In orbit or in space (task 170b) it is sent from the space views.
            let away = own.iter().any(|e| {
                world.flight_stage(e.id).is_some_and(|s| {
                    !matches!(
                        s,
                        rom_sim::FlightStage::Air | rom_sim::FlightStage::Climbing
                    )
                })
            });
            hud.help = if away {
                "Away from the ground: it trains and researches nothing; right-click a planet \
                 or a star in the space views to send it, Land to pick where it comes down"
            } else {
                "In the air: it trains and researches nothing until it lands; \
                 right-click to fly, Land to come down"
            }
            .into();
        }
        if hud.help.is_empty() && own.iter().any(|e| world.jump_charge(e.id).is_some()) {
            hud.help = "Charging a jump: it cannot move or fire until it leaves; \
                        any new order cancels the charge"
                .into();
        }
        // A capital's help line says what losing it means (task 131).
        if hud.help.is_empty() {
            let single = match own.as_slice() {
                [one] => Some(*one),
                [] => self.foreign.and_then(|id| present(world, id)),
                _ => None,
            };
            if let Some(help) = single.and_then(|e| crate::capital_view::capital_help(world, me, e))
            {
                hud.help = help;
            }
        }
        if hud.help.is_empty()
            && own.iter().any(|e| {
                rules.entity_types[&e.type_id]
                    .producer
                    .as_ref()
                    .is_some_and(|p| p.has_rally)
            })
        {
            hud.help = "Right-click the ground or a resource site to set the rally point".into();
        }
        let mut selected: Vec<u32> = own.iter().map(|e| e.id.0).collect();
        selected.extend(
            self.foreign
                .filter(|id| present(world, *id).is_some())
                .map(|id| id.0),
        );
        selected.sort_unstable();
        hud.selected = selected;
        let known_capitals = world.known_capitals(me);
        // The model a type is drawn with for its owner (task 145): the faction and age of the
        // owner's look, as in the world view.
        let looks: BTreeMap<PlayerId, (DefId, DefId)> = world
            .players()
            .map(|p| (p.id, (p.faction, p.age)))
            .collect();
        let model_of = |owner: PlayerId, kind: DefId| {
            let (faction, age) = looks.get(&owner)?;
            self.models
                .as_deref()?
                .resolve_any(kind, *faction, *age)
                .map(|m| m.index)
        };
        let card = |e: &Entity, foreign: bool| {
            let et = &rules.entity_types[&e.type_id];
            let attack = et.weapons.iter().map(|w| w.damage).max();
            let range = et.weapons.iter().map(|w| w.range_max).max();
            let workers = et
                .gather_site
                .as_ref()
                .map(|_| format!("{} / {}", world.occupants(e.id).len(), e.gather_slots));
            HudCard {
                icon: icon_of(et).to_owned(),
                model: model_of(e.owner, e.type_id),
                owner: u8::try_from(e.owner.0).unwrap_or(u8::MAX),
                name: rules.display_name(e.type_id, faction).to_owned(),
                foreign,
                capital: crate::capital_view::is_known_capital(&known_capitals, e.id),
                title: world.city_name(e.id).map(str::to_owned),
                renamable: !foreign && world.city_name(e.id).is_some(),
                controllable: !foreign
                    && self.direct.unit().is_none()
                    && crate::direct::view_for(world, me, e).is_some(),
                hp: (e.hp, e.max_hp),
                attack: attack.map(|a| a.to_string()),
                armour: (et.armor > 0).then(|| et.armor.to_string()),
                range: range.map(|r| {
                    if r == 0 {
                        "Melee".to_owned()
                    } else {
                        format!("{}", r / 1000)
                    }
                }),
                garrison: et.container.as_ref().map(|c| {
                    if world.is_carrier_type(e.type_id) {
                        format!(
                            "{} / {}",
                            world.carried_load(e.id),
                            world.carry_capacity(e.id)
                        )
                    } else {
                        format!("max {}", c.capacity)
                    }
                }),
                workers,
                inside: if foreign {
                    Vec::new()
                } else {
                    let mut inside = world.occupants(e.id);
                    if inside.is_empty() {
                        inside = world.passengers(e.id);
                    }
                    inside
                        .into_iter()
                        .take(12)
                        .filter_map(|id| world.entity(id))
                        .map(|w| {
                            let wet = &rules.entity_types[&w.type_id];
                            HudTile {
                                icon: icon_of(wet).to_owned(),
                                model: model_of(w.owner, w.type_id),
                                name: rules.display_name(w.type_id, faction).to_owned(),
                                count: 1,
                                hp_permille: (w.hp.max(0) * 1000 / w.max_hp.max(1)).min(1000)
                                    as u32,
                            }
                        })
                        .collect()
                },
                wealth: {
                    let mut lines = crate::hud::wealth_card(world, e);
                    // A caravan's next leg: the city it walks to (a freighter's comes from its
                    // legs, in the card itself).
                    if let Some(view) = self
                        .routes
                        .get(&e.id)
                        .filter(|_| !foreign && !world.is_spacecraft_type(e.type_id))
                    {
                        let city = if view.to_target {
                            view.target
                        } else {
                            view.home
                        };
                        lines.push(format!(
                            "Next: walk to {}",
                            crate::hud::city_label(world, city)
                        ));
                    }
                    // The routes in use against the limit (task 223): after the route's last
                    // line, or on a line of its own when the trader has none.
                    if !foreign && world.runs_routes(e.type_id) {
                        let running = world.trade_routes(e.owner).any(|r| r.trader == e.id);
                        match lines.last_mut() {
                            Some(last) if running => last.push_str(&format!(
                                " · trade routes {} / {}",
                                world.trade_routes(e.owner).count(),
                                crate::hud::caravan_limit(world, e.owner)
                            )),
                            _ => lines.push(crate::hud::trade_routes_line(world, e.owner)),
                        }
                    }
                    lines.extend(crate::space_view::holding_line(world, e));
                    if !foreign {
                        lines.extend(crate::hud::colony_lines(world, e));
                        lines.extend(crate::hud::market_lines(world, e));
                    }
                    if !foreign {
                        lines.extend(crate::space_view::charge_line(world, e));
                        lines.extend(crate::inhibitor_view::leg_line(world, e.id));
                        lines.extend(crate::space_view::flight_line(world, e));
                    }
                    lines
                },
                progress_pct: e.build_progress.map(|done| {
                    let sources = world
                        .players()
                        .find(|p| p.id == e.owner)
                        .map(|p| p.active_sources())
                        .unwrap_or_default();
                    let total = rules.build_ticks(e.type_id, &sources).max(1) as u64;
                    (u64::from(done) * 100 / total).min(100) as u32
                }),
            }
        };
        hud.selection = match own.as_slice() {
            [] => self
                .foreign
                .and_then(|id| present(world, id))
                .map_or(HudSelection::None, |e| {
                    HudSelection::Single(Box::new(card(e, true)))
                }),
            [one] => HudSelection::Single(Box::new(card(one, false))),
            many => {
                let mut tiles = Vec::new();
                for type_id in self.tile_types(world) {
                    let of_type: Vec<&&Entity> =
                        many.iter().filter(|e| e.type_id == type_id).collect();
                    let (hp, max) = of_type
                        .iter()
                        .fold((0, 0), |(h, m), e| (h + e.hp, m + e.max_hp));
                    let et = &rules.entity_types[&type_id];
                    tiles.push(HudTile {
                        icon: icon_of(et).to_owned(),
                        model: model_of(me, type_id),
                        name: rules.display_name(type_id, faction).to_owned(),
                        count: of_type.len(),
                        hp_permille: (hp.max(0) * 1000 / max.max(1)).min(1000) as u32,
                    });
                }
                HudSelection::Multiple {
                    total: many.len(),
                    tiles,
                }
            }
        };
        hud.palette = self.palette(world).map(|(palette, _)| palette);
        // Direct control (task 200): the unit's panel takes the palette's place.
        hud.direct = self.direct.hud(world, me);
        if hud.direct.is_some() {
            hud.palette = None;
        }
        hud.queue = match own.as_slice() {
            [one] if rules.entity_types[&one.type_id].producer.is_some() => {
                let rows: Vec<HudQueueItem> = one
                    .orders()
                    .iter()
                    .filter(|o| matches!(o.kind.as_str(), "train" | "research"))
                    .filter_map(|o| {
                        let def = o.subject?;
                        let total = o.total_ticks.unwrap_or(0);
                        let icon = crate::palette_icons::product_icon(
                            rules,
                            self.models.as_deref(),
                            faction,
                            age,
                            def,
                        );
                        Some(HudQueueItem {
                            icon: icon.art,
                            model: icon.model,
                            mark: icon.mark,
                            name: rules.display_name(def, faction).to_owned(),
                            progress_pct: (o.progress_ticks * 100)
                                .checked_div(total)
                                .map_or(0, |p| p.min(100) as u32),
                            blocked: match &o.status {
                                rom_sim::OrderStatus::Blocked(reason) => {
                                    Some(blocked_reason(reason))
                                }
                                _ => None,
                            },
                        })
                    })
                    .collect();
                Some(HudQueue {
                    more: rows.len().saturating_sub(3),
                    items: rows.into_iter().take(3).collect(),
                })
            }
            _ => None,
        };
        hud.trade_routes = world
            .trade_routes(me)
            .filter(|r| self.selection.contains(&r.trader))
            .filter_map(|r| {
                let (home, target) = world.entity(r.home).zip(world.entity(r.target))?;
                if home.pos.body != self.view.planet || target.pos.body != self.view.planet {
                    return None;
                }
                let pos = |p: Pos| SurfacePos {
                    face: p.face,
                    x: i64::from(p.x),
                    y: i64::from(p.y),
                };
                Some(rom_render::HudTradeRoute {
                    home: pos(home.pos),
                    target: pos(target.pos),
                    to_target: self.routes.get(&r.trader).is_some_and(|v| v.to_target),
                    length: r.length,
                })
            })
            .collect();
        hud.patrols = self.patrols(world);
        let tick = world.tick();
        self.bombardment(world, hud);
        self.shields(world, hud);
        // Stellarators at work (task 235); the scene draws those whose entity the player sees.
        hud.stellarators = crate::stellarator_view::hud_stellarators(world, self.view.planet);
        self.fields(world, hud);
        hud.markers = self
            .markers
            .iter()
            .map(|m| HudMarker {
                face: m.pos.face,
                x: m.pos.x,
                y: m.pos.y,
                kind: m.kind,
                age_ticks: tick.saturating_sub(m.tick).min(MARKER_TICKS) as u32,
                from: None,
            })
            .collect();
        // Where the selected units fire at the ground (task 142), with a line from each.
        for e in self.own_selected(world) {
            let Some(at) = e
                .orders()
                .front()
                .filter(|o| o.kind == "attack_ground")
                .and_then(|o| o.target_pos)
                .filter(|p| p.body == self.view.planet)
            else {
                continue;
            };
            let from = world.orbit(e.id).map_or(e.pos, |o| o.pos);
            hud.markers.push(HudMarker {
                face: at.face,
                x: at.x,
                y: at.y,
                kind: MarkerKind::Ground,
                age_ticks: 0,
                from: (from.body == at.body).then_some((from.face, from.x, from.y)),
            });
        }
        for (producer, rally) in world.rallies() {
            if !self.selection.contains(&producer) {
                continue;
            }
            let (Some(home), Some(at)) = (
                world.entity(producer).map(|e| e.pos),
                match rally {
                    rom_sim::Rally::Point(pos) => Some(pos),
                    rom_sim::Rally::Entity(id) => world.entity(id).map(|e| e.pos),
                },
            ) else {
                continue;
            };
            hud.markers.push(HudMarker {
                face: at.face,
                x: at.x,
                y: at.y,
                kind: MarkerKind::Rally,
                age_ticks: 0,
                from: Some((home.face, home.x, home.y)),
            });
        }
        let mut detail = None;
        if let Some(age) = self
            .placement
            .as_ref()
            .filter(|p| p.built())
            .and_then(|p| world.placement_discovery_age(me, p.def))
        {
            detail = Some(rejection_message(
                world,
                self.me(),
                &SimError::ResourceAgeRequired(age),
                None,
            ));
        } else if let Some(p) = self.placement.as_ref().filter(|p| p.valid == Some(false))
            && let Some(centre) = p.centre
        {
            // Say why the red footprint is red.
            let reason = ghost_check(world, me, p, centre, p.shown_facing())
                .err()
                .or_else(|| {
                    (p.built() && !self.builder_can_reach(world, p.def, centre))
                        .then_some(SimError::OtherBody)
                });
            if let Some(reason) = reason {
                detail = Some(rejection_message(world, self.me(), &reason, Some(p.def)));
            }
        }
        hud.painting = (self.brush.is_some() && self.placement.is_none() && !self.descend_pick
            || self.line_armed(world).is_some())
            && !self.view.in_space;
        hud.turnable = self.turnable(world) && !self.view.in_space;
        // A line being dragged shows its sites and their count and price (task 147b).
        hud.line = self.line_hud(world);
        if let Some(help) = self.line_help(world) {
            detail = Some(help);
        }
        // An armed tool keeps its short instruction on screen, first, above what it costs or
        // why it cannot stand there (task 165).
        if let Some(hint) = self.armed_hint(world) {
            hud.help = match detail {
                Some(detail) => format!("{hint}\n{detail}"),
                None => hint.to_owned(),
            };
            if let Some(pointer) = hud.pointer.as_mut() {
                pointer.hint = hint.to_owned();
            }
        } else if let Some(detail) = detail {
            hud.help = detail;
        }
        hud.placement = self
            .placement
            .as_ref()
            .filter(|_| self.line.is_none())
            .and_then(|p| {
                let facing = p.shown_facing();
                let (w, h) =
                    rom_sim::turned_size(p.footprint.0, p.footprint.1, facing, p.line_piece);
                p.centre.map(|c| HudPlacement {
                    face: c.face,
                    width: w.clamp(1, 255) as u8,
                    height: h.clamp(1, 255) as u8,
                    x: c.x,
                    y: c.y,
                    kind: u16::try_from(p.def.0).unwrap_or(u16::MAX),
                    owner: me.0 as u8,
                    valid: p.valid,
                    facing,
                    size: (
                        p.footprint.0.clamp(1, 255) as u8,
                        p.footprint.1.clamp(1, 255) as u8,
                    ),
                    line_piece: p.line_piece,
                })
            });
        let city_selected = own.iter().any(|e| {
            rules.entity_types[&e.type_id]
                .territory
                .as_ref()
                .is_some_and(|t| t.is_city)
        });
        let placing_city = self.placement.as_ref().is_some_and(|p| {
            rules.entity_types[&p.def]
                .territory
                .as_ref()
                .is_some_and(|t| t.is_city)
        });
        let needs_radius = self.placement.as_ref().is_some_and(|p| {
            rules.entity_types[&p.def]
                .placement_rules
                .iter()
                .any(|r| r.rule == rom_rules::PlacementKind::InCityRadius)
        });
        hud.capitals = crate::capital_view::shown_capitals(world, me, self.view.planet);
        hud.city_names = crate::city_view::shown_names(world, me, self.view.planet, &hud.capitals);
        hud.city_names.extend(crate::stellarator_view::shown_labels(
            world,
            me,
            self.view.planet,
        ));
        hud.city_radii = world
            .entities()
            .filter(|e| e.pos.body == self.view.planet)
            .filter_map(|e| {
                let territory = rules.entity_types[&e.type_id].territory.as_ref()?;
                if !territory.is_city {
                    return None;
                }
                let economic = if (city_selected || needs_radius)
                    && e.owner == me
                    && e.build_progress.is_none()
                    && !e.neutralised
                {
                    world.city_economic_radius(e.id)
                } else {
                    0
                };
                let spacing = if placing_city {
                    rules.constant("city.spacing").unwrap_or(0)
                } else {
                    0
                };
                (economic > 0 || spacing > 0).then_some(HudCityRadius {
                    face: e.pos.face,
                    x: e.pos.x,
                    y: e.pos.y,
                    economic,
                    spacing,
                    minimap: city_selected && economic > 0,
                })
            })
            .collect();
        if let Some((text, at)) = &self.message
            && tick.saturating_sub(*at) <= self.message_life
        {
            hud.events.push(text.clone());
            hud.event_about = self.message_about.map(|id| id.0);
        }
    }
}

/// What a jump inhibitor does, from its `et_inhibitor` row (task 104).
/// A market button (task 107): the resource's picture, the trade and its price now, and why
/// it cannot be pressed (no research, not enough to pay or to sell).
/// The Delete button's name: what goes and, for construction sites, what comes back.
fn delete_label(world: &World, ids: &[EntityId]) -> String {
    let rules = world.rules();
    let mut back: BTreeMap<DefId, i64> = BTreeMap::new();
    for id in ids {
        for (resource, amount) in world.delete_refund(*id) {
            *back.entry(resource).or_default() += amount;
        }
    }
    let what = match ids {
        [one] => world
            .entity(*one)
            .map_or_else(String::new, |e| format!(" {}", rules.def(e.type_id).name)),
        _ => format!(" {} selected", ids.len()),
    };
    if back.is_empty() {
        format!("Delete{what} (Del)")
    } else {
        let refund = back
            .iter()
            .map(|(resource, amount)| format!("{amount} {}", rules.def(*resource).name))
            .collect::<Vec<_>>()
            .join(", ");
        format!("Delete{what} (Del): {refund} back")
    }
}

fn trade_button(
    world: &World,
    me: PlayerId,
    button: &mut HudButton,
    resource: DefId,
    buying: bool,
    own: &[&Entity],
) {
    let rules = world.rules();
    button.icon = crate::hud::resource_icon(rules, resource);
    let name = &rules.def(resource).name;
    let currency = own.iter().find_map(|e| world.market_currency(e.id));
    let (Some(currency), Some(quote)) = (currency, world.market_quote(me, resource)) else {
        button.name = name.clone();
        return;
    };
    let money = &rules.def(currency).name;
    let (verb, price) = if buying {
        ("Buy", quote.buy)
    } else {
        ("Sell", quote.sell)
    };
    button.name = format!("{verb} {} {name}", quote.lot);
    button.price = if buying {
        format!("Costs {price} {money}")
    } else {
        format!("Pays {price} {money}")
    };
    let shown = u32::try_from(price.max(0)).unwrap_or(u32::MAX);
    button.mark = if buying {
        rom_render::IconMark::Buy(shown)
    } else {
        rom_render::IconMark::Sell(shown)
    };
    let (paid, need) = if buying {
        (currency, quote.buy)
    } else {
        (resource, quote.lot)
    };
    let have = world
        .players()
        .find(|p| p.id == me)
        .and_then(|p| p.resources.get(&paid).copied())
        .unwrap_or(0);
    button.state = if !world.can_trade(me) {
        ButtonState::Locked {
            reason: format!(
                "Needs {}",
                crate::hud::rule_tech_name(world, rom_sim::RULE_MARKET_TRADING)
            ),
        }
    } else if own.iter().all(|e| e.build_progress.is_some()) {
        ButtonState::Locked {
            reason: "The market is not finished yet".into(),
        }
    } else if have < need {
        ButtonState::Unaffordable {
            missing: vec![(crate::hud::resource_icon(rules, paid), need - have)],
        }
    } else {
        ButtonState::Ready
    };
}

/// Why a jump to another star cluster is refused (task 163): "Other clusters open in the Age of
/// Abundance", naming the first age of the galactic tier from the rules.
pub(crate) fn cluster_closed_message(rules: &rom_rules::Rules) -> String {
    match rules.first_age_of_rank(rom_rules::CLUSTER_JUMP_RANK) {
        Some(age) => format!("Other clusters open in the {}", rules.def(age.id).name),
        None => "Other clusters are out of reach".into(),
    }
}

/// Translate rejected placement and research orders into the rule the player can fix.
/// Why a power of the good is not open yet (task 233): the counter it waits for.
fn power_locked(g: &rom_sim::GoodProgress, body: bool) -> String {
    if body {
        format!(
            "Terraform {} more bodies first ({}/{})",
            g.terraform_needed.saturating_sub(g.terraformed),
            g.terraformed,
            g.terraform_needed
        )
    } else {
        format!(
            "Bring {} more created bodies to life first ({}/{})",
            g.create_needed.saturating_sub(g.created_living),
            g.created_living,
            g.create_needed
        )
    }
}

/// Why a power of the evil is not open yet (task 234): the counter it waits for.
fn evil_locked(g: &rom_sim::EvilProgress) -> String {
    if g.planets_open() {
        format!(
            "Destroy {} more planets first ({}/{})",
            g.planets_needed.saturating_sub(g.planets),
            g.planets,
            g.planets_needed
        )
    } else {
        format!(
            "Destroy {} more cities first ({}/{})",
            g.cities_needed.saturating_sub(g.cities),
            g.cities,
            g.cities_needed
        )
    }
}

fn rejection_message(
    world: &World,
    me: PlayerId,
    error: &SimError,
    subject: Option<DefId>,
) -> String {
    match error {
        SimError::CannotLiftOff => "It needs its Lift-off Engines first".into(),
        SimError::NotAirborne => "It is not in the air".into(),
        SimError::Airborne => "It is in the air: land it first".into(),
        SimError::InvalidCarryTarget => "That relic is no longer available".into(),
        SimError::CannotCarry => "This unit cannot carry that".into(),
        SimError::CarrierFull => "Already carrying".into(),
        SimError::NoHomeCity => "No home city on this world".into(),
        SimError::RouteTooShort => format!(
            "Too close for a trade route ({} tiles)",
            world.rules().constant("trade.min_route").unwrap_or(0) / 1000
        ),
        SimError::NotATradePartner => "Not a trade partner".into(),
        SimError::CaravanLimit => format!(
            "Trade route limit reached: {}",
            crate::hud::trade_routes_line(world, me)
        ),
        SimError::CitiesTooClose => format!(
            "Too close to another city ({} tiles)",
            world.rules().constant("city.spacing").unwrap_or(0) / 1000
        ),
        SimError::ResourceAgeRequired(age) => {
            format!("Deposit usable in the {}", world.rules().def(*age).name)
        }
        SimError::NotInOwnTerritory => "Outside your borders".into(),
        SimError::MilitiaOutsideTerritory => {
            "Militia are called up and stood down only inside your borders".into()
        }
        SimError::CannotCallUp => "Only workers can be called up as militia".into(),
        SimError::CannotStandDown => "Only militia stand down".into(),
        SimError::CannotDescend => "Choose open land of a habitable planet".into(),
        SimError::NoDormantSurface => {
            "Only a moon or asteroid not yet brought to life can be brought to life".into()
        }
        SimError::NotYourLiving => "Only a planet you brought to life can be painted".into(),
        SimError::NoSurfaceGenerator => "This match cannot generate a world at random".into(),
        SimError::NotGood => {
            "Only an ascended player of the good terraforms and creates".into()
        }
        SimError::PowerLocked => match (world.good_progress(me), world.evil_progress(me)) {
            (Some(g), _) if g.bodies_open() => power_locked(&g, false),
            (Some(g), _) => power_locked(&g, true),
            (None, Some(g)) => evil_locked(&g),
            (None, None) => error.to_string(),
        },
        SimError::NotEvil => "Only an ascended player of the evil destroys".into(),
        SimError::NotAForeignCity => "Choose a city of another player".into(),
        SimError::AlliedTarget => "An ally is there: the evil spares its allies".into(),
        SimError::NotDestructible => {
            "The galactic centre, its black hole, Empyrean and the stars themselves cannot be \
             destroyed this way"
                .into()
        }
        // Task 235: the stellarator's own wait, and its other refusals.
        SimError::PowerCooling if subject.is_some_and(|s| world.is_stellarator_type(s)) => {
            match world.good_progress(me) {
                Some(g) => format!(
                    "Not ready again yet: {}",
                    crate::ascension_view::clock(
                        world,
                        g.stellarator_ready.saturating_sub(world.tick())
                    )
                ),
                None => error.to_string(),
            }
        }
        SimError::NoStellaratorSite
        | SimError::NotAStellarator
        | SimError::StellaratorBusy
        | SimError::NotYourLink
        | SimError::NoLink
        | SimError::CannotGoThrough
        | SimError::StellaratorReceiving => crate::stellarator_view::message(error),
        SimError::PowerCooling if world.evil_progress(me).is_some() => {
            "Not ready again yet: one power at a time, each with its wait".into()
        }
        SimError::PowerCooling => match world.good_progress(me) {
            Some(g) => {
                let ready = if g.stars_open() && g.star_ready > world.tick() {
                    g.star_ready.max(g.body_ready)
                } else {
                    g.body_ready
                };
                format!(
                    "Not ready again yet: {}",
                    crate::ascension_view::clock(world, ready.saturating_sub(world.tick()))
                )
            }
            None => error.to_string(),
        },
        SimError::NoFreeOrbit => {
            "Choose a free orbit within the system, clear of the star and the other orbits".into()
        }
        SimError::NoRoomForStar => "Choose a point clear of every system".into(),
        SimError::Settled => "A city stands on this planet: it can no longer be painted".into(),
        SimError::OrdersClosed if world.is_ascended(me) => {
            "Ascended: you command nothing on the ground until you descend".into()
        }
        SimError::InForeignTerritory => "Another nation's territory".into(),
        SimError::OtherBody => "No selected builder can reach this site (another planet)".into(),
        SimError::NotInCityRadius => "Outside a city's economic radius".into(),
        SimError::CannotBoard => "Cannot board that ship".into(),
        SimError::ShipNotLanded => {
            "The ship must land first: troops board and leave it only on the ground".into()
        }
        SimError::OffShore => {
            "Sail to a coast first: troops board and step ashore within three tiles of land".into()
        }
        SimError::BoundToOrbit => "A satellite moves only within its orbit".into(),
        SimError::ClusterClosed => cluster_closed_message(world.rules()),
        SimError::NeedsMarketTrading => format!(
            "Trading at the market needs {}",
            crate::hud::rule_tech_name(world, rom_sim::RULE_MARKET_TRADING)
        ),
        SimError::NotTradeable => "That resource is not traded at the market".into(),
        SimError::CannotDelete => "A finished city cannot be deleted: it can only be captured".into(),
        SimError::NoGroundWeapon => {
            "Only weapons that throw a projectile fire at the ground, where they can hit".into()
        }
        SimError::PassengersAboard => "Units are aboard: land the ship first".into(),
        SimError::InsufficientResources
            if subject.is_some_and(|r| world.rules().resources.contains_key(&r)) =>
        {
            "Not enough to trade".into()
        }
        SimError::NeedsInterstellarTrade => format!(
            "Trade with another star system needs {} (spaceport research)",
            crate::hud::rule_tech_name(world, rom_sim::RULE_INTERSTELLAR_TRADE)
        ),
        SimError::NoRoomAboard => "No room aboard".into(),
        SimError::Aboard => "Aboard a ship in space: land it first".into(),
        SimError::CannotLand => {
            "Cannot land there: open ground only (aircraft also on an own airfield), ships outside enemy cities".into()
        }
        SimError::NotLanded => "Not on the ground".into(),
        SimError::CannotClimb => "Orbital craft climb from a planet's air to its orbit".into(),
        SimError::CraftInOrbit => {
            "Orbital craft hold their orbit: attack, board a carrier or come down".into()
        }
        SimError::CannotUnload => "Nobody to set down here".into(),
        SimError::CityLimit => "City limit reached".into(),
        SimError::Locked => subject.map_or("Needs a prerequisite".into(), |id| {
            format!("Needs {}", crate::hud::unmet(world, me, id))
        }),
        SimError::Unavailable => "Unavailable to your faction".into(),
        SimError::AlreadyResearched => "Already researched".into(),
        SimError::ResearchQueued => "Research already queued".into(),
        SimError::ExclusiveResearch => "Another research choice excludes this technology".into(),
        SimError::PlacementOverlap => "Another building occupies this footprint".into(),
        SimError::GateOffLine => "A gate goes into a straight run of your own wall".into(),
        SimError::UnbuildableTerrain => "Cannot build on this terrain".into(),
        SimError::UnfitForCover(terrain) => format!(
            "Cannot stand in {}: the units trained here cannot move through it",
            world.rules().def(*terrain).name
        ),
        SimError::OutsideMap | SimError::CrossesFaceEdge => {
            "Footprint extends beyond the buildable surface".into()
        }
        SimError::NotOnTerrain
        | SimError::NotAdjacentTerrain
        | SimError::NotNearType
        | SimError::TooCloseToType
        | SimError::TooCloseToEnemyCity
        | SimError::NotOnNode
        | SimError::NotOnLayer => {
            let rules = world.rules();
            let kind = match error {
                SimError::NotOnTerrain => rom_rules::PlacementKind::OnTerrain,
                SimError::NotAdjacentTerrain => rom_rules::PlacementKind::AdjacentTerrain,
                SimError::NotNearType => rom_rules::PlacementKind::NearType,
                SimError::TooCloseToType => rom_rules::PlacementKind::MinDistanceType,
                SimError::TooCloseToEnemyCity => rom_rules::PlacementKind::MinDistanceEnemyCity,
                SimError::NotOnNode => rom_rules::PlacementKind::OnNode,
                _ => rom_rules::PlacementKind::OnLayer,
            };
            let rule = subject
                .and_then(|id| rules.entity_types.get(&id))
                .and_then(|t| t.placement_rules.iter().find(|r| r.rule == kind));
            let target = rule
                .and_then(|r| r.ref_def_id)
                .map(|id| rules.def(id).name.as_str())
                .unwrap_or("the required terrain or layer");
            match kind {
                rom_rules::PlacementKind::AdjacentTerrain => format!("Must touch {target}"),
                rom_rules::PlacementKind::NearType => format!("Must be near {target}"),
                rom_rules::PlacementKind::MinDistanceType => format!("Too close to {target}"),
                rom_rules::PlacementKind::MinDistanceEnemyCity => {
                    "Too close to an enemy city".into()
                }
                _ => format!("Must be on {target}"),
            }
        }
        SimError::AlreadyCapital => "This city is your capital already".into(),
        SimError::CapitalMoving => "Your capital is moving already".into(),
        SimError::CapitalMoveCooling => format!(
            "Your capital moved lately: next move in {}",
            crate::ascension_view::clock(
                world,
                world.capital_move_ready(me).saturating_sub(world.tick())
            )
        ),
        _ => error.to_string(),
    }
}

mod formations;
mod lines;
mod pointer;
#[cfg(test)]
mod tests;
