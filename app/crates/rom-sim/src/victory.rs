// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Match options, player defeat and team victory timers.

use crate::{PlayerId, SimError, World};
use rom_rules::{DefId, EntityClass, Rules, VictoryRule};
use std::collections::{BTreeMap, BTreeSet};

/// The match's capital or total-conquest elimination rule.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Elimination {
    /// Lose only after the last city and unit are gone; a lost capital passes on to the largest
    /// city left (task 221: the default).
    #[default]
    Conquest,
    /// Capital hold: lose after an uninterrupted enemy capital occupation.
    Capital,
    /// Lose as soon as an enemy captures the capital.
    SuddenDeath,
}

impl Elimination {
    /// The setup's spelling, as the `match_option_choice` rows of `elimination` name it.
    pub fn key(self) -> &'static str {
        match self {
            Self::Conquest => "conquest",
            Self::Capital => "capital",
            Self::SuddenDeath => "sudden_death",
        }
    }

    /// Reads `conquest`, `capital` (capital hold) or `sudden_death`.
    pub fn parse(text: &str) -> Option<Self> {
        match text
            .trim()
            .to_ascii_lowercase()
            .replace([' ', '-'], "_")
            .as_str()
        {
            "conquest" => Some(Self::Conquest),
            "capital" | "capital_hold" => Some(Self::Capital),
            "sudden_death" => Some(Self::SuddenDeath),
            _ => None,
        }
    }
}

/// Whether a city's area limits where buildings stand (setup option, task 158).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CityArea {
    /// A building placed `in_city_radius` stands inside one of its owner's city areas.
    #[default]
    LimitsBuilding,
    /// Such a building may also stand anywhere inside its owner's borders. The city areas still
    /// grow with their buildings and are still what a city's shield covers.
    Free,
}

impl CityArea {
    /// The setup's spelling: `on` (the area limits building) or `off`.
    pub fn key(self) -> &'static str {
        match self {
            Self::LimitsBuilding => "on",
            Self::Free => "off",
        }
    }

    /// Reads `on` or `off`.
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "on" => Some(Self::LimitsBuilding),
            "off" => Some(Self::Free),
            _ => None,
        }
    }
}

/// Match settings supplied during world construction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchOptions {
    /// The elimination choice from the match setup.
    pub elimination: Elimination,
    /// Enabled rule families; their thresholds and durations come from victory rows.
    pub victories: BTreeSet<VictoryRule>,
    /// Whether the city area limits building (task 158); on by default.
    pub city_area: CityArea,
    /// The economy's pace (task 159): gathering rate and research time, 100 % by default.
    pub pace: crate::EconomyPace,
    /// The curfew roster in force (task 184), as the setup wrote it or as a host entry replaced
    /// it during play (task 188); empty for none. The simulation keeps it for the match's
    /// leader and the views and never reads it.
    pub curfew: String,
    /// Whether a player's builders may build in an ally's territory, for that ally (task 192);
    /// off by default.
    pub cooperative_building: bool,
    /// Whether the setup forbids switching teams during the match (task 196); off by default:
    /// players may switch.
    pub fixed_teams: bool,
    /// An open world (task 260): free slots are dormant players, a defeated player's slot is
    /// reset, and the match never ends; off by default.
    pub open_world: bool,
}

impl Default for MatchOptions {
    fn default() -> Self {
        Self {
            elimination: Elimination::Conquest,
            victories: [VictoryRule::Conquest, VictoryRule::Territory].into(),
            city_area: CityArea::LimitsBuilding,
            pace: crate::EconomyPace::default(),
            curfew: String::new(),
            cooperative_building: false,
            fixed_teams: false,
            open_world: false,
        }
    }
}

/// Current participation status, separate from immutable player setup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerStatus {
    /// Still participating in the match.
    Playing,
    /// Eliminated and unable to issue orders.
    Defeated,
    /// Member of the winning team.
    Won,
    /// Left the material plane (task 76): owns nothing material, counts in no victory or defeat
    /// check of the material game and may descend again; defeated only when its avatar on
    /// Empyrean is killed (task 232).
    Ascended,
    /// A free slot of an open world (task 260): owns nothing, sees nothing, gives no orders and
    /// counts in no victory, score or report until a person takes it.
    Dormant,
}

/// Why a match reached its end (task 117).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndReason {
    /// The setup had a human player and every human player is defeated.
    NoHumanLeft,
    /// Every computer player is defeated or ascended and one team of humans remains; they may
    /// keep playing.
    LastStanding {
        /// The remaining team.
        team: u32,
    },
    /// An ascended player won the match (task 233: the good created `ascended.good_star_n`
    /// stars); the match ends for everyone.
    AscendedVictory {
        /// The winner.
        player: PlayerId,
    },
}

/// The end of a match: decided in the simulation at the tick it happens, kept afterwards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MatchEnd {
    /// The tick the end was reached.
    pub tick: u64,
    /// Why.
    pub reason: EndReason,
}

/// The first completed victory, retained while subsequent ticks continue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// No enabled victory has completed.
    Playing,
    /// A team completed this rule at the supplied simulation tick.
    Won {
        /// Winning team number.
        team: u32,
        /// Rule family from the victory row.
        rule: VictoryRule,
        /// Completed simulation tick.
        tick: u64,
    },
}

#[derive(Debug)]
pub(crate) struct VictoryState {
    pub options: MatchOptions,
    pub statuses: BTreeMap<PlayerId, PlayerStatus>,
    pub timers: BTreeMap<(DefId, u32), u64>,
    pub outcome: Outcome,
    /// Ground tiles eligible for the territory victory, across all surfaces.
    pub ownable_tiles: u64,
    pub land_owned: BTreeMap<PlayerId, u64>,
    /// The players people play, from the setup (task 117); empty in matches without people.
    pub humans: BTreeSet<PlayerId>,
    /// The end of the match, once reached.
    pub end: Option<MatchEnd>,
    /// The open-world state (task 260); empty in other matches.
    pub open: crate::OpenWorld,
}

impl VictoryState {
    pub fn new(
        rules: &Rules,
        players: &BTreeMap<PlayerId, crate::Player>,
    ) -> Result<Self, SimError> {
        let elimination = rules
            .match_options
            .get("elimination")
            .and_then(|row| Elimination::parse(&row.default_value))
            .ok_or(SimError::InvalidOptions)?;
        Ok(Self {
            options: MatchOptions {
                elimination,
                ..MatchOptions::default()
            },
            statuses: players
                .keys()
                .map(|id| (*id, PlayerStatus::Playing))
                .collect(),
            timers: BTreeMap::new(),
            outcome: Outcome::Playing,
            ownable_tiles: 0,
            land_owned: BTreeMap::new(),
            humans: BTreeSet::new(),
            end: None,
            open: crate::OpenWorld::default(),
        })
    }
}

impl World {
    /// Selects match settings during construction, before any tick or accepted order.
    /// Works with flat, spherical and universe constructors alike.
    pub fn with_match_options(mut self, options: MatchOptions) -> Result<Self, SimError> {
        if self.tick != 0
            || !self.pending.is_empty()
            || !options.pace.is_valid()
            || options.victories.iter().any(|rule| {
                !matches!(rule, VictoryRule::Conquest | VictoryRule::Territory)
                    || !self.rules.victories.values().any(|row| row.rule == *rule)
            })
        {
            return Err(SimError::InvalidOptions);
        }
        self.victory.options = options;
        Ok(self)
    }

    /// Sets the city area option of the setup (task 158), before the first tick.
    pub fn set_city_area(&mut self, city_area: CityArea) -> Result<(), SimError> {
        if self.tick != 0 {
            return Err(SimError::InvalidOptions);
        }
        self.victory.options.city_area = city_area;
        Ok(())
    }

    /// Selects the elimination rule during construction (task 221), before the first tick.
    pub fn with_elimination(mut self, elimination: Elimination) -> Result<Self, SimError> {
        self.set_elimination(elimination)?;
        Ok(self)
    }

    /// Sets the elimination rule of the setup (task 221), before the first tick.
    pub fn set_elimination(&mut self, elimination: Elimination) -> Result<(), SimError> {
        if self.tick != 0 {
            return Err(SimError::InvalidOptions);
        }
        self.victory.options.elimination = elimination;
        Ok(())
    }

    /// Sets the cooperative building option of the setup (task 192), before the first tick.
    pub fn set_cooperative_building(&mut self, on: bool) -> Result<(), SimError> {
        if self.tick != 0 {
            return Err(SimError::InvalidOptions);
        }
        self.victory.options.cooperative_building = on;
        Ok(())
    }

    /// Puts a player in a team before the first tick: the teams a setup chose (task 195) and
    /// the script line `team` (task 192). Setup gives every player its own team first; the
    /// neutral player stays in its own.
    pub fn set_team_for_setup(&mut self, player: PlayerId, team: u32) -> Result<(), SimError> {
        if self.tick != 0 {
            return Err(SimError::InvalidOptions);
        }
        if player == PlayerId(0) {
            return Err(SimError::InvalidPlayer);
        }
        self.players
            .get_mut(&player)
            .ok_or(SimError::InvalidPlayer)?
            .team = team;
        Ok(())
    }

    /// Settings selected when the world was built.
    pub fn match_options(&self) -> &MatchOptions {
        &self.victory.options
    }

    /// Names the players people play (task 117), before the first tick. A human seat a
    /// computer takes over later stays human. Matches without humans never end.
    pub fn set_humans(&mut self, humans: &[PlayerId]) -> Result<(), SimError> {
        if self.tick != 0
            || humans
                .iter()
                .any(|p| *p == PlayerId(0) || !self.players.contains_key(p))
        {
            return Err(SimError::InvalidPlayer);
        }
        self.victory.humans = humans.iter().copied().collect();
        Ok(())
    }

    /// The players people play, in id order.
    pub fn humans(&self) -> impl Iterator<Item = PlayerId> + '_ {
        self.victory.humans.iter().copied()
    }

    /// Whether people play `player`.
    pub fn is_human(&self, player: PlayerId) -> bool {
        self.victory.humans.contains(&player)
    }

    /// The end of the match, once reached (task 117): every human defeated, or only humans
    /// left. The world goes on stepping if asked; the end stays as first reached.
    pub fn match_end(&self) -> Option<MatchEnd> {
        self.victory.end
    }

    /// Current status in player id order; neutral player 0 never participates in victory.
    pub fn player_status(&self, player: PlayerId) -> Option<PlayerStatus> {
        self.victory.statuses.get(&player).copied()
    }

    /// Refuses orders from a defeated, ascended, dormant or suspended player.
    pub(crate) fn check_orders_open(&self, player: PlayerId) -> Result<(), SimError> {
        if self.is_suspended(player) {
            return Err(SimError::Suspended);
        }
        // A victory is a notice, not an end: the match goes on (task 76). The defeated give no
        // orders, nor do the ascended to anything material.
        if matches!(
            self.player_status(player),
            Some(PlayerStatus::Defeated | PlayerStatus::Ascended | PlayerStatus::Dormant)
        ) {
            return Err(SimError::OrdersClosed);
        }
        Ok(())
    }

    /// The first victory, or Playing while the match is undecided.
    pub fn outcome(&self) -> &Outcome {
        &self.victory.outcome
    }

    /// Active territory timers keyed by victory definition and team, storing end ticks.
    pub fn victory_timers(&self) -> &BTreeMap<(DefId, u32), u64> {
        &self.victory.timers
    }

    fn defeat(&mut self, player: PlayerId, capturer: Option<PlayerId>) {
        self.victory.statuses.insert(player, PlayerStatus::Defeated);
        let tick = self.tick;
        if let Some(t) = self.tally_mut(player) {
            t.defeated = Some((tick, capturer));
        }
        let entities: Vec<_> = self
            .entities()
            .filter(|e| e.owner == player)
            .map(|e| e.id)
            .collect();
        for id in entities {
            if let Some(owner) = capturer {
                self.change_owner(id, owner);
            } else {
                self.cancel_entity_orders(id);
            }
        }
        // Ships between surfaces are still this player's units and change hands too.
        let pct = self
            .rules
            .constant("economy.cancel_refund_pct")
            .expect("refund");
        for transit in self
            .space
            .transits
            .values_mut()
            .filter(|t| t.entity.owner == player)
        {
            let e = &mut transit.entity;
            if let Some(owner) = capturer {
                let site = e.build_progress.is_some();
                self.types.remove(e.owner, e.type_id, e.id, site);
                self.types.add(owner, e.type_id, e.id, site);
                e.owner = owner;
            }
            for order in std::mem::take(&mut e.orders) {
                self.stats.orders_cancelled += 1;
                if matches!(order.kind.as_str(), "train" | "research") {
                    for (resource, amount) in order.payment {
                        let balance = self
                            .players
                            .get_mut(&player)
                            .expect("defeated owner")
                            .resources
                            .entry(resource)
                            .or_default();
                        *balance = balance
                            .saturating_add((i128::from(amount) * i128::from(pct) / 100) as i64);
                    }
                }
            }
            let max = self
                .rules
                .entity_stat(
                    "hp",
                    e.type_id,
                    self.rules.entity_types[&e.type_id].hp,
                    &self.players[&e.owner].active_sources(),
                    &rom_rules::Context::default(),
                )
                .max(1);
            e.hp = (i128::from(e.hp) * i128::from(max) / i128::from(e.max_hp.max(1))) as i64;
            e.max_hp = max;
        }
    }

    fn eliminate_players(&mut self) {
        let mut defeated = Vec::new();
        // Players that still own a city or a unit anywhere, ships in transit included. Under the
        // capital rules too once the evil has destroyed something (task 234): a player left with
        // nothing has no capital left to hold.
        let conquest = self.victory.options.elimination == Elimination::Conquest;
        let destroyed = !self.destruction.cities.is_empty() || !self.destruction.bodies.is_empty();
        let forces: BTreeSet<PlayerId> = if conquest || destroyed {
            self.entities()
                .chain(self.transits().map(|t| &t.entity))
                .filter(|e| {
                    self.is_city_type(e.type_id)
                        || self.rules.entity_types[&e.type_id].class == EntityClass::Unit
                })
                .map(|e| e.owner)
                .collect()
        } else {
            BTreeSet::new()
        };
        for player in self.players.values() {
            // The match goes on after a victory (task 76): the winners can still be defeated.
            if player.id == PlayerId(0)
                || !matches!(
                    self.player_status(player.id),
                    Some(PlayerStatus::Playing | PlayerStatus::Won)
                )
            {
                continue;
            }
            // A suspended player is not defeated while frozen (task 264): the hold of its taken
            // capital waits, as it waits out a curfew.
            if self.is_suspended(player.id) {
                if let Some(hold) = self.capture.holds.get_mut(&player.id) {
                    hold.1 = hold.1.saturating_add(1);
                }
                continue;
            }
            if conquest || (destroyed && !forces.contains(&player.id)) {
                if !forces.contains(&player.id) {
                    defeated.push((player.id, None));
                }
                continue;
            }
            let capturer = self
                .capital(player.id)
                .and_then(|id| self.entity(id))
                .filter(|capital| self.enemies(player.id, capital.owner))
                .map(|e| e.owner);
            let Some(capturer) = capturer else {
                self.capture.holds.remove(&player.id);
                continue;
            };
            // The hold of a taken capital waits out a curfew (task 184).
            if self.spared(capturer, player.id) {
                if let Some(hold) = self.capture.holds.get_mut(&player.id) {
                    hold.1 = hold.1.saturating_add(1);
                }
                continue;
            }
            let team = self.players[&capturer].team;
            let hold = self
                .capture
                .holds
                .entry(player.id)
                .or_insert((team, self.tick));
            if hold.0 != team {
                *hold = (team, self.tick);
            }
            let duration = self
                .rules
                .constant("victory.capital_hold_ticks")
                .expect("capital hold") as u64;
            if self.victory.options.elimination == Elimination::SuddenDeath
                || self.tick.saturating_sub(hold.1) >= duration
            {
                defeated.push((player.id, Some(capturer)));
            }
        }
        for (player, capturer) in defeated {
            self.defeat(player, capturer);
        }
    }

    fn win(&mut self, team: u32, rule: VictoryRule) {
        self.victory.outcome = Outcome::Won {
            team,
            rule,
            tick: self.tick,
        };
        for player in self
            .players
            .values()
            .filter(|p| p.id != PlayerId(0) && p.team == team)
        {
            if self.victory.statuses[&player.id] == PlayerStatus::Playing {
                self.victory.statuses.insert(player.id, PlayerStatus::Won);
            }
        }
    }

    pub(crate) fn update_victory(&mut self) {
        // The first victory is kept; defeats go on being checked while the match goes on.
        self.eliminate_players();
        // An open world has no winner but an ascended one (task 260).
        if self.victory.outcome == Outcome::Playing && !self.victory.options.open_world {
            self.check_victories();
        }
        self.check_end();
    }

    /// Reaches the end of a match: when an ascended player has won (task 233), in any match;
    /// in a match with people in it (task 117) also when every human is defeated, or when every
    /// other player is defeated or ascended and one team of humans remains. Ascended humans are
    /// still in the match.
    /// An open world never ends (task 260): its ascended wins are recorded instead.
    fn check_end(&mut self) {
        if self.victory.end.is_some() {
            return;
        }
        if self.victory.options.open_world {
            self.record_open_wins();
            return;
        }
        if let Some(player) = self.ascended_victor() {
            self.victory.end = Some(MatchEnd {
                tick: self.tick,
                reason: EndReason::AscendedVictory { player },
            });
            return;
        }
        if self.victory.humans.is_empty() {
            return;
        }
        let reason = if self
            .victory
            .humans
            .iter()
            .all(|p| self.player_status(*p) == Some(PlayerStatus::Defeated))
        {
            EndReason::NoHumanLeft
        } else if let Some(team) = self.last_standing()
            && self.players.keys().all(|p| {
                *p == PlayerId(0)
                    || self.victory.humans.contains(p)
                    || matches!(
                        self.player_status(*p),
                        Some(PlayerStatus::Defeated | PlayerStatus::Ascended)
                    )
            })
        {
            EndReason::LastStanding { team }
        } else {
            return;
        };
        self.victory.end = Some(MatchEnd {
            tick: self.tick,
            reason,
        });
    }

    fn check_victories(&mut self) {
        // Solo benchmarks and cooperative scenarios have no opposing team to defeat.
        let initial: BTreeSet<_> = self
            .players
            .values()
            .filter(|p| p.id != PlayerId(0))
            .map(|p| p.team)
            .collect();
        let alive: BTreeSet<_> = self
            .players
            .values()
            .filter(|p| {
                p.id != PlayerId(0) && self.player_status(p.id) == Some(PlayerStatus::Playing)
            })
            .map(|p| p.team)
            .collect();
        let rows: Vec<_> = self
            .rules
            .victories
            .values()
            .filter(|row| self.victory.options.victories.contains(&row.rule))
            .cloned()
            .collect();
        for row in rows {
            match row.rule {
                VictoryRule::Conquest if initial.len() > 1 && alive.len() == 1 => {
                    self.win(*alive.first().expect("one team"), row.rule);
                    return;
                }
                VictoryRule::Territory => {
                    let mut shares: BTreeMap<u32, u64> = BTreeMap::new();
                    for (player, tiles) in &self.victory.land_owned {
                        // A suspended player's land stays its own but wins nothing (task 264).
                        if *player != PlayerId(0)
                            && alive.contains(&self.players[player].team)
                            && self.player_status(*player) != Some(PlayerStatus::Defeated)
                            && !self.is_suspended(*player)
                        {
                            *shares.entry(self.players[player].team).or_default() += tiles;
                        }
                    }
                    self.victory.timers.retain(|(victory, team), _| {
                        *victory != row.id
                            || shares.get(team).is_some_and(|tiles| {
                                self.victory.ownable_tiles > 0
                                    && i128::from(*tiles) * 100
                                        >= i128::from(self.victory.ownable_tiles)
                                            * i128::from(row.threshold)
                            })
                    });
                    for (team, tiles) in shares {
                        if self.victory.ownable_tiles == 0
                            || i128::from(tiles) * 100
                                < i128::from(self.victory.ownable_tiles) * i128::from(row.threshold)
                        {
                            continue;
                        }
                        let end = self
                            .victory
                            .timers
                            .entry((row.id, team))
                            .or_insert_with(|| {
                                self.tick.saturating_add(row.timer_ticks.max(0) as u64)
                            });
                        if self.tick >= *end {
                            self.win(team, row.rule);
                            return;
                        }
                    }
                }
                _ => {}
            }
        }
    }
}
