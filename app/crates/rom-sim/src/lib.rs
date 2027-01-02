// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Deterministic game simulation.

mod aircraft;
mod airlift;
mod alerts;
mod ascension;
mod avatars;
mod avoidance;
mod capture;
mod city_names;
mod colony;
mod combat;
mod commands;
mod construction;
mod creation;
mod curfew;
mod destruction;
mod diplomacy;
mod drones;
mod economy;
mod entity;
mod fields;
mod footing;
mod formation;
mod fortification;
mod gathering;
mod geometry;
mod hash;
mod healing;
mod income;
mod index;
mod intel;
mod jumps;
mod leap;
mod life;
mod map;
mod market;
mod math;
mod militia;
mod movement;
mod open_world;
mod orbit_motion;
mod orbital;
mod orbiters;
mod order;
mod pace;
mod pathing;
mod placement;
mod production;
mod rally;
mod regenerate;
mod research;
mod rng;
mod scenario;
mod shields;
mod snapshot;
mod space;
mod spatial;
#[cfg(test)]
mod sphere_tests;
mod stains;
mod stance;
mod stellarator;
mod succession;
mod surface;
mod suspension;
mod swimming;
mod tactics;
mod tally;
mod territory;
mod tiles;
mod transport;
mod universe;
mod victory;
mod vision;
mod wealth;
mod world;

pub use aircraft::LANDING_MARGIN;
pub use airlift::{BuildingFlight, FlightStage};
pub use alerts::{Alert, AlertKind};
pub use ascension::AscensionProject;
pub use avatars::{ASCEND_EVIL, ASCEND_GOOD, AscendedPath, Side};
pub use capture::CaptureCountdown;
pub use city_names::{RENAME_CITY, clean_city_name};
pub use combat::{BLAST_MEMORY_TICKS, Blast, Wreck};
pub use construction::{diagonal_side, is_line_piece, snap_facing, turned_footprint, turned_size};
pub use creation::{
    CREATE_BODY, CREATE_STAR, CreatedBody, CreatedStar, CreationSnapshot, GoodProgress,
    map_point_text, parse_map_point,
};
pub use destruction::{
    DESTROY_CITY, DESTROY_PLANET, DESTROY_STAR, DestroyedBody, DestroyedCity, DestroyedSystem,
    DestructionSnapshot, EvilProgress, is_destruction,
};
pub use diplomacy::{ACCEPT_TEAM, DECLINE_TEAM, LEAVE_TEAM, MAX_TEAMS, REQUEST_TEAM, TeamRequest};
pub use drones::{Cloud, Joining, TURN_PER_TICK};
pub use entity::{Entity, EntityId, Player, PlayerId};
pub use fields::FieldLink;
pub use fortification::{LineSite, MAX_LINE_SITES};
pub use geometry::Topology;
pub use income::Income;
pub use intel::{
    CapitalLevel, CapitalMemory, KnownCapital, RULE_ALL_CAPITALS, RULE_CAPITAL_CITY,
    RULE_CAPITAL_PLANET, RULE_CAPITAL_SYSTEM, RULE_PLANET_SURVEY,
};
pub use jumps::{
    ArrivalBlow, ArrivalStrike, FieldLeg, Inhibition, InhibitorField, JumpCharge,
    RULE_INTERSTELLAR_TRADE, RULE_ROUTE_SENSORS, RULE_ROUTE_SURVEY,
};
pub use leap::Leap;
pub use life::{DormantSurface, Living};
pub use map::MapGrid;
pub use market::{MarketQuote, RULE_MARKET_TRADING};
pub use math::{Pos, integer_sqrt};
pub use militia::{CALL_UP, STAND_DOWN};
pub use open_world::OpenWorld;
pub use order::{Command, Order, OrderFailure, OrderId, OrderKindKey, OrderStatus};
pub use pace::EconomyPace;
pub use pathing::PathStats;
pub use placement::CITY_SITE_RADIUS;
pub use rally::Rally;
pub use regenerate::{GeneratedSurface, REGENERATE, SurfaceGenerator};
pub use rng::SimRng;
pub use scenario::Playthrough;
pub use shields::{Interception, SHIELD_MEMORY_TICKS, ShieldHit, ShieldPool, ShieldView};
pub use snapshot::*;
pub use space::{BodyClaim, BodyYield, Orbit, OrbitalShot, Transit};
pub use stains::{BUILDING_STAIN_PERMILLE, STAIN_FLOOR, Stain, UNIT_STAIN_PERMILLE};
pub use stellarator::{
    ADDRESS_COUNT, CLOSE_STELLARATOR, DIAL_STELLARATOR, GO_THROUGH, PLACE_STELLARATOR,
    PlacedStellarator, RULE_STELLARATOR_SURVEY, RingLink, StellaratorAddress, StellaratorLink,
    StellaratorSnapshot, is_stellarator_order,
};
pub use succession::{CAPITAL_LOSS_TAG, CAPITAL_MOVE_PRICE, CapitalMove, MOVE_CAPITAL};
pub use surface::Surface;
pub use tally::{HistorySample, PlayerTally, ScoreParts};
pub use transport::SHORE_REACH;
pub use universe::{BodyId, BodyInfo, PlanetSurface, RouteInfo, SystemInfo, UniverseSetup};
pub use victory::{
    CityArea, Elimination, EndReason, MatchEnd, MatchOptions, Outcome, PlayerStatus,
};
pub use vision::{RememberedBuilding, Sighting};
pub use wealth::TradeRoute;
pub use world::{Stats, World};

use rom_rules::DefId;
use thiserror::Error;

/// Invalid setup or input, rejected without changing simulation state.
#[derive(Debug, Clone, Error, PartialEq, Eq)]
pub enum SimError {
    /// Carry requires a free carry-mode node or the executor's current cargo.
    #[error("invalid carry target")]
    InvalidCarryTarget,
    /// The executor lacks the node's required role tag.
    #[error("executor lacks the node claim tag")]
    CannotCarry,
    /// Each carrier can hold only one node.
    #[error("carrier already holds a node")]
    CarrierFull,
    /// There is no completed own city on this surface.
    #[error("no home city")]
    NoHomeCity,
    /// A route must connect distinct cities at the configured minimum distance.
    #[error("trade route is too short")]
    RouteTooShort,
    /// Routes require an own or allied completed city and a route-capable trader.
    #[error("not a trade partner")]
    NotATradePartner,
    /// All the player's route slots are occupied or reserved.
    #[error("caravan limit reached")]
    CaravanLimit,
    /// The match has ended or the issuing player has been defeated.
    #[error("player cannot issue orders after defeat or victory")]
    OrdersClosed,
    /// Match options reference unsupported or missing rules.
    #[error("invalid match options")]
    InvalidOptions,
    /// The executor is neutralised or assimilating.
    #[error("executor is neutralised or assimilating")]
    InactiveExecutor,
    /// Combat requires an existing enemy target.
    #[error("invalid attack target")]
    InvalidAttackTarget,
    /// No player may harm another while a curfew is in force (task 184).
    #[error("no attacks between players during the curfew")]
    Curfew,
    /// The server suspended the issuing player (task 264): every order is refused.
    #[error("this player is suspended")]
    Suspended,
    /// The target belongs to a suspended player (task 264), whose domain cannot be harmed.
    #[error("that player is suspended: their domain cannot be harmed")]
    SuspendedTarget,
    /// Healing requires another friendly entity with the supported tag.
    #[error("invalid heal target")]
    InvalidHealTarget,
    /// The selected definition is not a combat stance.
    #[error("invalid combat stance")]
    InvalidStance,
    /// Map dimensions or storage are invalid.
    #[error("invalid map dimensions or terrain storage")]
    InvalidMap,
    /// A map cell references something other than terrain.
    #[error("unknown terrain {0:?}")]
    UnknownTerrain(DefId),
    /// A type is absent from the entity catalogue.
    #[error("unknown entity type {0:?}")]
    UnknownType(DefId),
    /// A player has not been established for the world.
    #[error("unknown player {0:?}")]
    UnknownPlayer(PlayerId),
    /// Player setup includes duplicate ids or invalid faction/age definitions.
    #[error("invalid player setup")]
    InvalidPlayer,
    /// An entity id is absent or has been despawned.
    #[error("unknown executor {0:?}")]
    UnknownExecutor(EntityId),
    /// An executor belongs to a different player.
    #[error("executor {0:?} belongs to another player")]
    ForeignOwner(EntityId),
    /// A command names an absent order vocabulary key.
    #[error("unknown order kind {0}")]
    UnknownKind(String),
    /// The executor lacks the required component.
    #[error("executor is missing component {0}")]
    MissingComponent(String),
    /// Supplied targets do not match the order vocabulary.
    #[error("wrong target shape")]
    WrongTargetShape,
    /// Initial positions must be on the generated map.
    #[error("spawn position is outside the map")]
    OutsideMap,
    /// A monotonic identifier cannot be incremented further.
    #[error("simulation identifiers exhausted")]
    IdExhausted,
    /// Required constants or movement values are invalid.
    #[error("invalid simulation rules: {0}")]
    InvalidRules(&'static str),
    /// No matching production row or valid subject class exists.
    #[error("production is not permitted")]
    ProductionUnavailable,
    /// The executor is an unfinished site.
    #[error("executor is incomplete")]
    IncompleteExecutor,
    /// The subject is absent from the faction roster.
    #[error("subject is unavailable to this faction")]
    Unavailable,
    /// A terrain resource required by this building has not been discovered yet.
    #[error("resource deposit requires age {0:?}")]
    ResourceAgeRequired(DefId),
    /// Subject prerequisites are unmet.
    #[error("subject is locked")]
    Locked,
    /// A successor in the subject's upgrade line is already unlocked.
    #[error("entity type is obsolete")]
    Obsolete,
    /// The building has been upgraded in place by a research and left the build menu
    /// (`Rules::is_superseded_building`).
    #[error("building is superseded by its upgrade")]
    Superseded,
    /// An entity limit has been reached.
    #[error("entity limit reached")]
    LimitReached,
    /// The producer's order queue is full.
    #[error("production queue is full")]
    QueueFull,
    /// One or more resource balances cannot cover the payment.
    #[error("insufficient resources")]
    InsufficientResources,
    /// A nonrepeatable technology has already been researched.
    #[error("technology is already researched")]
    AlreadyResearched,
    /// This player already has an order for the technology.
    #[error("technology is already queued")]
    ResearchQueued,
    /// Another technology in this exclusive group is researched or queued.
    #[error("exclusive technology conflict")]
    ExclusiveResearch,
    /// On a sphere, a building footprint must lie within one face.
    #[error("building footprint crosses a face edge")]
    CrossesFaceEdge,
    /// The footprint intersects another building or reserved construction.
    #[error("building footprint overlaps")]
    PlacementOverlap,
    /// A covered terrain tile cannot support construction.
    #[error("terrain is not buildable")]
    UnbuildableTerrain,
    /// Ground cover (a forest) where only buildings whose units can all move through it stand,
    /// and this one trains units that cannot (task 172).
    #[error("units trained here cannot move through this terrain")]
    UnfitForCover(DefId),
    /// Resource setup names a nonresource definition.
    #[error("unknown resource {0:?}")]
    UnknownResource(DefId),
    /// Harvesting requires a complete, friendly site with a compatible resource.
    #[error("invalid harvest target")]
    InvalidHarvestTarget,
    /// The attack target is not visible to the attacking player.
    #[error("attack target is hidden")]
    TargetHidden,
    /// The player's cities already reach the city limit.
    #[error("city limit reached")]
    CityLimit,
    /// Another city stands closer than the minimum city spacing.
    #[error("too close to another city")]
    CitiesTooClose,
    /// Placement rule `in_own_territory`: a footprint tile is outside own borders.
    #[error("placement must be inside own territory")]
    NotInOwnTerritory,
    /// Free colonisation: the city's footprint lies in another player's territory.
    #[error("a city cannot be founded inside another player's territory")]
    InForeignTerritory,
    /// Placement rule `in_city_radius`: no own city's economic radius covers the centre.
    #[error("placement must be inside a city's economic radius")]
    NotInCityRadius,
    /// Placement rule `on_terrain`: a footprint tile is not the required terrain.
    #[error("placement must be on the required terrain")]
    NotOnTerrain,
    /// Placement rule `adjacent_terrain`: no tile touching the footprint is the terrain.
    #[error("placement must touch the required terrain")]
    NotAdjacentTerrain,
    /// Placement rule `near_type`: no own entity of the type is near enough.
    #[error("placement must be near the required type")]
    NotNearType,
    /// Placement rule `min_distance_type`: an entity of the type is too close.
    #[error("placement is too close to an entity of the excluded type")]
    TooCloseToType,
    /// Placement rule `min_distance_enemy_city`: an enemy city is too close.
    #[error("placement is too close to an enemy city")]
    TooCloseToEnemyCity,
    /// Placement rule `on_node`: the centre is not on a node of the type.
    #[error("placement must be on the required node")]
    NotOnNode,
    /// Placement rule `on_layer`: a footprint tile is on another layer.
    #[error("placement must be on the required layer")]
    NotOnLayer,
    /// A local order's target is on another body's surface.
    #[error("target is on another body")]
    OtherBody,
    /// The body is unknown, has no surface, or cannot take the requested surface.
    #[error("unknown body {0:?}")]
    UnknownBody(BodyId),
    /// The universe data is inconsistent.
    #[error("invalid universe: {0}")]
    InvalidUniverse(&'static str),
    /// A snapshot is inconsistent with itself or with the rules it is restored onto.
    #[error("invalid snapshot: {0}")]
    InvalidSnapshot(&'static str),
    /// The unit cannot occupy system space or its owner has not reached space.
    #[error("entity cannot enter system space")]
    CannotEnterSpace,
    /// No route connects the current system to the travel destination.
    #[error("invalid or unreachable system destination")]
    InvalidTravelTarget,
    /// The target cannot take this unit aboard: not an own carrier, a carrier that does not
    /// accept it, or one that is neither landed on the unit's planet nor orbiting it above an
    /// own spaceport.
    #[error("cannot board that carrier")]
    CannotBoard,
    /// The carrier has no room for the unit.
    #[error("no room aboard")]
    NoRoomAboard,
    /// The executor is aboard a ship that has not landed; it can only act once unloaded.
    #[error("unit is aboard a ship in space")]
    Aboard,
    /// A landing needs a carrier in orbit of that planet and open ground outside enemy cities.
    #[error("cannot land there")]
    CannotLand,
    /// A satellite moves only within the orbit it was launched into.
    #[error("a satellite moves only within its orbit")]
    BoundToOrbit,
    /// Troops board and leave a ship only while it stands on the ground.
    #[error("the ship must land first: troops board and leave it only on the ground")]
    ShipNotLanded,
    /// A ship at sea takes troops aboard and sets them ashore only near land: within
    /// `SHORE_REACH` of a tile they can stand on (task 167).
    #[error(
        "the ship is too far from the shore: troops board and step ashore within three tiles of land"
    )]
    OffShore,
    /// Lifting off needs a landed ship.
    #[error("ship has not landed")]
    NotLanded,
    /// Unloading needs passengers and a landed carrier, or one in orbit above an own spaceport.
    #[error("cannot unload here")]
    CannotUnload,
    /// An orbital craft climbs only from a planet of a star system, and only when not in orbit.
    #[error("cannot climb to orbit from here")]
    CannotClimb,
    /// An orbital craft in orbit can only fight there, board a carrier or come down.
    #[error("an orbital craft cannot leave its orbit on its own")]
    CraftInOrbit,
    /// The producer's type has no rally point (`et_producer.has_rally`).
    #[error("this producer has no rally point")]
    NoRallyPoint,
    /// A rally point names an entity that does not exist.
    #[error("invalid rally target")]
    InvalidRallyTarget,
    /// A carrier cannot be disbanded with units aboard.
    #[error("units are aboard")]
    PassengersAboard,
    /// Only a `handicap` technology can be granted, and only before the first tick.
    #[error("not a handicap technology, or the match has started")]
    NotAHandicap,
    /// The catalogue cannot supply the requested headless scenario.
    #[error("no eligible {0} for movement scenario")]
    ScenarioUnavailable(&'static str),
    /// `raze` takes an own building; a finished city cannot be razed.
    #[error("cannot raze that")]
    CannotRaze,
    /// `delete` takes an own unit or building; a finished city cannot be deleted (task 142).
    #[error("a finished city cannot be deleted")]
    CannotDelete,
    /// `attack_ground` needs a weapon that throws a projectile at the ground there (task 142).
    #[error("no weapon that can fire at the ground there")]
    NoGroundWeapon,
    /// A movement order's subject must be a formation.
    #[error("unknown formation")]
    UnknownFormation,
    /// `guard` takes an own or allied entity other than the guard itself.
    #[error("invalid guard target")]
    InvalidGuardTarget,
    /// Task 163: the voyage jumps between star clusters, which opens only with the galactic
    /// map-scale tier (`rom_rules::CLUSTER_JUMP_RANK`).
    #[error("jumps to other star clusters open in a later age")]
    ClusterClosed,
    /// A space freighter trades with another star system only after the research that
    /// enables interstellar trade.
    #[error("trade with another star system needs interstellar trade")]
    NeedsInterstellarTrade,
    /// A descent needs open land of a habitable planet (task 76).
    #[error("cannot descend there: choose open land of a habitable planet")]
    CannotDescend,
    #[error("the side and the avatar are chosen once per ascension")]
    PathChosen,
    #[error("choose as the avatar a land unit your faction could train")]
    NotAnAvatar,
    /// Task 233: terraforming and creating are for an ascended player of the good.
    #[error("only an ascended player of the good may do that")]
    NotGood,
    /// Task 233: the power is not open yet (bodies to terraform, created bodies to bring to
    /// life).
    #[error("that power is not open yet")]
    PowerLocked,
    /// Task 233: the power is cooling down.
    #[error("that power is not ready again yet")]
    PowerCooling,
    /// Task 233: a planet body is created on a free orbit of a star system's plane.
    #[error("choose a free orbit within a star system")]
    NoFreeOrbit,
    /// Task 233: a star is created at a point of the star map clear of every system.
    #[error("choose a point of the star map clear of every system")]
    NoRoomForStar,
    /// Task 235: a stellarator stands on open land of a planet with a surface, never Empyrean.
    #[error("choose open land of a planet with a surface")]
    NoStellaratorSite,
    /// Task 235: the order needs a stellarator.
    #[error("that is not a stellarator")]
    NotAStellarator,
    /// Task 235: dialing needs an idle stellarator.
    #[error("that stellarator is dialing or receiving")]
    StellaratorBusy,
    /// Task 235: an address is three symbols 0-9A-Z.
    #[error("an address is three symbols, 0-9 and A-Z")]
    NoAddress,
    /// Task 235: only the player whose link it is closes it, from the dialing side.
    #[error("only the player that dialed closes the link, from the dialing side")]
    NotYourLink,
    /// Task 235: the stellarator has no link to close.
    #[error("that stellarator has no link")]
    NoLink,
    /// Task 235: spacecraft, ships in orbit and passengers do not pass through a stellarator.
    #[error("that cannot pass through a stellarator")]
    CannotGoThrough,
    /// Task 235: travel is one way, from the dialing side.
    #[error("that stellarator receives: travellers leave from the dialing one")]
    StellaratorReceiving,
    /// Task 234: destroying is for an ascended player of the evil.
    #[error("only an ascended player of the evil may do that")]
    NotEvil,
    /// Task 234: the city power targets a city of another player.
    #[error("choose a city of another player")]
    NotAForeignCity,
    /// Task 234: the evil targets only players it is not allied with.
    #[error("an ally of yours has something there")]
    AlliedTarget,
    /// Task 234: Empyrean, the galactic centre and stars by themselves cannot be destroyed.
    #[error("that cannot be destroyed")]
    NotDestructible,
    /// Only a resource body with a dormant surface can be brought to life (task 77).
    #[error("only a moon or asteroid not yet brought to life can be")]
    NoDormantSurface,
    /// Only the ascended player that brought a planet to life paints it.
    #[error("only a planet you brought to life can be painted")]
    NotYourLiving,
    /// A city stands on the planet: it is no longer painted.
    #[error("a city stands on this planet: it can no longer be painted")]
    Settled,
    /// The subject of a `paint` order is not a brush of the rules.
    #[error("unknown brush")]
    UnknownBrush,
    /// Task 258: this match has no planet generator installed, so no world is generated at random.
    #[error("this match cannot generate a world at random")]
    NoSurfaceGenerator,
    /// Task 107: trading at a market needs the research that enables `market_trading`.
    #[error("trading at the market needs a research")]
    NeedsMarketTrading,
    /// Task 107: the subject is not traded at the market (or not yet known to the player).
    #[error("that resource is not traded at the market")]
    NotTradeable,
    /// Task 141: only a worker with a call-up (`et_call_up`) is called up as militia.
    #[error("this unit cannot be called up as militia")]
    CannotCallUp,
    /// Task 141: only militia stand down.
    #[error("only militia stand down")]
    CannotStandDown,
    /// Task 141: a unit is called up or stood down only while it stands on its owner's
    /// territory.
    #[error("militia are called up and stood down only inside own territory")]
    MilitiaOutsideTerritory,
    /// Task 144: only an own city (or city site) is renamed.
    #[error("only an own city can be renamed")]
    NotACity,
    /// Task 144: a city's name keeps at least one printable character.
    #[error("a city needs a name")]
    EmptyName,
    /// Task 147: a line is laid of a fortification segment, a minefield of a mine.
    #[error("not a fortification segment or a minefield")]
    NotALine,
    /// Task 147: a line or minefield lays at most `MAX_LINE_SITES` sites.
    #[error("too long a line or too large a minefield")]
    LineTooLong,
    /// Task 165: a gate goes into a line only over a straight run of the player's own segments
    /// of the line it belongs to, as wide as the gate.
    #[error("a gate goes into a straight run of its own line")]
    GateOffLine,
    /// Task 169: only a unit tagged `jumper` whose player researched its jetpacks jumps.
    #[error("this unit cannot jump")]
    CannotJump,
    /// Task 169: the unit jumped lately (or is in the air) and cannot jump again yet.
    #[error("the jetpack is cooling down")]
    JumpCooling,
    /// Task 169: no free land to come down on near the point.
    #[error("no free land to come down on there")]
    NoLandingGround,
    /// Task 169: a standing shield field blocks the air above its line too.
    #[error("a shield field is in the way")]
    FieldInTheWay,
    /// Task 169: only a ship in orbit drops its passengers.
    #[error("only a ship in orbit can drop troops")]
    NotInOrbit,
    /// Task 169: none of the ship's passengers can be dropped (orbital drop not researched, or
    /// no infantry aboard).
    #[error("no passenger can be dropped from orbit")]
    CannotDrop,
    /// Task 169: troops are dropped onto visible free land of the planet below.
    #[error("drop onto visible open land of the planet below")]
    DropZone,
    /// Task 170: only a finished building with lift-off engines lifts off.
    #[error("this building cannot lift off: it needs its lift-off engines")]
    CannotLiftOff,
    /// Task 170: the order is for a building in the air.
    #[error("the building is not in the air")]
    NotAirborne,
    /// Task 170: the building is in the air; it must land first.
    #[error("the building is in the air: land it first")]
    Airborne,
    /// Task 170b: the building's engines do not reach that far in its owner's age (its stat
    /// `lift_reach`: its planet, its star system, other stars).
    #[error("the building cannot fly that far yet")]
    BeyondReach,
    /// Task 170b: a building lands on another planet only where its owner has a city or nobody
    /// has one.
    #[error("another player's cities hold that planet")]
    ForeignPlanet,
    /// Task 170b: a building below half its hit points does not jump.
    #[error("the building is too damaged to jump: below half its hit points")]
    TooDamagedToJump,
    /// Task 196: the setup forbids switching teams during the match.
    #[error("the setup forbids switching teams")]
    TeamsFixed,
    /// Task 196: the player is already in that team.
    #[error("already in that team")]
    AlreadyInTeam,
    /// Task 196: no player who could answer is in that team.
    #[error("no such team")]
    NoSuchTeam,
    /// Task 196: no standing request of that player to the team, or it was already answered.
    #[error("no such request to join the team")]
    NoTeamRequest,
    /// Task 196: the player is alone in its team: there is nothing to leave.
    #[error("alone in the team already")]
    TeamOfOne,
    /// Task 221: the city is the capital already.
    #[error("that city is the capital already")]
    AlreadyCapital,
    /// Task 221: a capital move is under way.
    #[error("the capital is moving already")]
    CapitalMoving,
    /// Task 221: the capital moved lately; the next move waits.
    #[error("the capital moved lately")]
    CapitalMoveCooling,
}

#[cfg(test)]
mod airlift_space_tests;
#[cfg(test)]
mod airlift_tests;
#[cfg(test)]
mod ascension_tests;
#[cfg(test)]
mod avatars_tests;
#[cfg(test)]
mod city_names_tests;
#[cfg(test)]
mod cluster_jumps_tests;
#[cfg(test)]
mod cooperative_tests;
#[cfg(test)]
mod creation_tests;
#[cfg(test)]
mod destruction_tests;
#[cfg(test)]
mod fields_tests;
#[cfg(test)]
mod footing_tests;
#[cfg(test)]
mod fortification_tests;
#[cfg(test)]
mod gate_insert_tests;
#[cfg(test)]
mod leap_tests;
#[cfg(test)]
mod life_tests;
#[cfg(test)]
mod militia_tests;
#[cfg(test)]
mod stellarator_tests;
#[cfg(test)]
mod succession_tests;
#[cfg(test)]
mod support_tests;
#[cfg(test)]
mod switch_tests;
#[cfg(test)]
mod tally_tests;
#[cfg(test)]
mod team_tests;
#[cfg(test)]
mod turned_footprint_tests;
#[cfg(test)]
mod victory_tests;
