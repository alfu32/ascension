// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! A match's whole setup as plain data, and the one way to build it: the app, `rom serve` and
//! every follower build the same world from the same settings.

use rom_mapgen::{GeneratedMap, SpherePlanet, Universe};
use rom_sim::{CityArea, EconomyPace, Elimination, PlayerId};

use crate::computer::{ComputerPlayers, Spec};
use crate::content::{
    ContentRequest, generate_content, generate_sphere_content, generate_universe_content,
};
use crate::core::MatchCore;
use crate::script_setup::ScriptSetup;
use crate::setup::{Match, build_flat, build_sphere, build_universe};

/// What a match is played on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MapKind {
    /// A flat map.
    Flat,
    /// One sphere planet of this many tiles per face edge.
    Sphere(u32),
    /// A universe of star systems (the game).
    #[default]
    Universe,
}

/// Everything a match is built from before its first tick.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MatchSettings {
    /// Style, seed, players and sizes of the map.
    pub content: ContentRequest,
    /// Flat map, single planet or universe.
    pub map: MapKind,
    /// Every player starts in the age of this ordinal.
    pub age: Option<i64>,
    /// What a script sets up before the first tick (test setups).
    pub script: ScriptSetup,
    /// The computer players' profiles and difficulties, slot by slot; `None` for none at all.
    pub ai: Option<Vec<Spec>>,
    /// The players people play; every other player is a computer (unless `ai` is `None`).
    pub humans: Vec<PlayerId>,
    /// Whether the city area limits building (task 158); on by default.
    pub city_area: CityArea,
    /// When a player is out (task 221): conquest by default (the capital passes on), or capital
    /// hold or sudden death for short matches.
    pub elimination: Elimination,
    /// The economy's pace (task 159): gathering rate and research time, 100 % by default.
    pub pace: EconomyPace,
    /// The curfew roster (task 184): weekly UTC hours without attacks between players; empty
    /// by default.
    pub curfew: crate::curfew::Roster,
    /// Whether builders may build in an ally's territory, for the ally (task 192); off by
    /// default; every edition offers it (docs/editions.md).
    pub cooperative_building: bool,
    /// The team each player chose (task 195), in player order: 0 for none (a team of one, the
    /// default), otherwise 1 to [`crate::MAX_TEAMS`]; empty when nobody chose.
    pub teams: Vec<u32>,
    /// Whether the setup forbids switching teams during the match (task 196); off by default:
    /// players may ask to join another team and leave their own.
    pub fixed_teams: bool,
    /// An open world (task 260): the players of `humans` are free slots, dormant until a person
    /// takes one; a defeated player's slot is reset and the match never ends. Off by default.
    pub open_world: bool,
}

/// The map, planet or universe a match was built on.
#[derive(Debug)]
pub enum Generated {
    /// A flat map.
    Flat(GeneratedMap),
    /// One sphere planet.
    Sphere(SpherePlanet),
    /// A universe; its planets are made on first visit from this recipe.
    Universe(Universe),
}

/// A match built from its settings, before the first tick.
#[derive(Debug)]
pub struct Built {
    /// The world and the players' starts.
    pub game: Match,
    /// The computer players (their handicaps are already granted in the world).
    pub computers: ComputerPlayers,
    /// What the world was built on.
    pub generated: Generated,
    /// The faction of each player, in player order.
    pub factions: Vec<rom_rules::DefId>,
}

impl MatchSettings {
    /// Generates the content and builds the world, the script's setup and the computer players.
    pub fn build(&self) -> Result<Built, String> {
        let request = &self.content;
        let setup_error = |error| format!("setting up the match: {error}");
        // An open world's free slots get no start (task 260).
        let dormant: std::collections::BTreeSet<PlayerId> = if self.open_world {
            self.humans.iter().copied().collect()
        } else {
            Default::default()
        };
        let ((mut game, sites), generated, factions) = match self.map {
            MapKind::Universe => {
                let content = generate_universe_content(request)?;
                let game = build_universe(
                    &content.rules,
                    &content.universe,
                    &content.factions,
                    request.seed,
                    self.age,
                    &self.script,
                    &dormant,
                )
                .map_err(setup_error)?;
                (
                    game,
                    Generated::Universe(content.universe),
                    content.factions,
                )
            }
            MapKind::Sphere(n) => {
                let content = generate_sphere_content(request, n)?;
                let game = build_sphere(
                    &content.rules,
                    &content.planet,
                    &content.factions,
                    request.seed,
                    self.age,
                    &self.script,
                    &dormant,
                )
                .map_err(setup_error)?;
                (game, Generated::Sphere(content.planet), content.factions)
            }
            MapKind::Flat => {
                let content = generate_content(request)?;
                let game = build_flat(
                    &content.rules,
                    &content.map,
                    &content.factions,
                    request.seed,
                    self.age,
                    &self.script,
                    &dormant,
                )
                .map_err(setup_error)?;
                (game, Generated::Flat(content.map), content.factions)
            }
        };
        // Every map kind takes the script's age, technology and ascension grants while the
        // players are made (task 212); a universe match applies the rest itself (task 110).
        if self.map != MapKind::Universe {
            self.script.apply_grants(&mut game.world)?;
        }
        // The setup's city area option (task 158), before the computer players look at the world.
        game.world
            .set_city_area(self.city_area)
            .map_err(|error| format!("the city area option: {error}"))?;
        // The elimination rule (task 221), likewise.
        game.world
            .set_elimination(self.elimination)
            .map_err(|error| format!("the elimination rule: {error}"))?;
        // The economy's pace (task 159), likewise.
        game.world
            .set_pace(self.pace)
            .map_err(|error| format!("the economy pace: {error}"))?;
        // The curfew roster (task 184), likewise; the leader switches it by its clock.
        game.world
            .set_curfew_roster(self.curfew.text())
            .map_err(|error| format!("the curfew roster: {error}"))?;
        // Cooperative building (task 192), likewise.
        game.world
            .set_cooperative_building(self.cooperative_building)
            .map_err(|error| format!("the cooperative building option: {error}"))?;
        // Whether teams may change during the match (task 196), likewise.
        game.world
            .set_fixed_teams(self.fixed_teams)
            .map_err(|error| format!("the team switching option: {error}"))?;
        // The teams chosen at setup (task 195), then a script's own team lines.
        crate::teams::apply_teams(&mut game.world, &self.teams)?;
        self.script.apply_teams(&mut game.world)?;
        // A script's requests to join a team (task 196), once the teams stand.
        self.script.apply_team_requests(&mut game.world)?;
        // The match ends when no human is left in it (task 117).
        game.world
            .set_humans(&self.humans)
            .map_err(|error| format!("the human players: {error}"))?;
        // An open world (task 260): the planned sites, and the free slots dormant.
        if self.open_world {
            let dormant: Vec<PlayerId> = dormant.into_iter().collect();
            game.world
                .set_open_world(sites, &dormant)
                .map_err(|error| format!("the open world: {error}"))?;
        }
        let computers = match &self.ai {
            Some(specs) => {
                ComputerPlayers::new(&mut game.world, specs, request.seed, &self.humans)?
            }
            None => ComputerPlayers::empty(),
        };
        Ok(Built {
            game,
            computers,
            generated,
            factions,
        })
    }
}

impl Built {
    /// The universe, in a universe match.
    pub fn universe(&self) -> Option<&Universe> {
        match &self.generated {
            Generated::Universe(universe) => Some(universe),
            _ => None,
        }
    }

    /// The match's leader.
    pub fn leader(self) -> MatchCore {
        let universe = match self.generated {
            Generated::Universe(universe) => Some(universe),
            _ => None,
        };
        MatchCore::new(self.game.world, self.computers, universe)
    }

    /// A follower of the leader built from the same settings.
    pub fn follower(self) -> MatchCore {
        let universe = match self.generated {
            Generated::Universe(universe) => Some(universe),
            _ => None,
        };
        MatchCore::follower(self.game.world, universe)
    }
}
