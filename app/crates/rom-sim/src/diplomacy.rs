// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Switching teams during a match (task 196).
//!
//! A player asks to join another team (`request_team`, the team in the order's text); the
//! request shows to that team's members, and the first of them to accept it (`accept_team`, the
//! asking player's id in the text) brings the player in. A member may decline it instead
//! (`decline_team`); once every member able to answer has declined, it is gone. A request
//! expires after `team.request_ticks`. A player leaves its team with `leave_team` and becomes a
//! team of one: [`MAX_TEAMS`] + its id, as at setup, or the first number above every team in use
//! when another player holds that one.
//!
//! Joining or leaving makes the new teammates allies at once, so attacks between them stop
//! (every attack and every hit asks [`World::may_harm`]). The player and its former teammates
//! become enemies only after `team.grace_ticks`: until then neither harms the other. Every
//! switch is an ordinary order with no executor, applied at once between two ticks and
//! journalled like any other; the setup may forbid them all (`MatchOptions::fixed_teams`).
//!
//! The world also keeps, per pair of players, the last tick one damaged the other
//! ([`World::last_fight`]): computer players answer requests from it. Requests and grace times
//! are hashed and saved; the fights are saved but not hashed, since only the computer players
//! read them and their answers reach every machine as journalled orders.

use crate::{Command, EntityId, OrderId, PlayerId, PlayerStatus, SimError, World};
use std::collections::BTreeMap;

/// The order that asks to join the team named by its text.
pub const REQUEST_TEAM: &str = "request_team";
/// The order by which a member of the team asked brings in the player named by its text.
pub const ACCEPT_TEAM: &str = "accept_team";
/// The order by which a member of the team asked declines the request of the player named by
/// its text.
pub const DECLINE_TEAM: &str = "decline_team";
/// The order that leaves the player's team.
pub const LEAVE_TEAM: &str = "leave_team";

/// The most teams a setup offers; a player alone in its team is `MAX_TEAMS` + its id.
pub const MAX_TEAMS: u32 = 4;

/// A request to join a team, while it stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamRequest {
    /// Who asks.
    pub player: PlayerId,
    /// The team asked.
    pub team: u32,
    /// The tick it was made at.
    pub tick: u64,
    /// The members who declined it, in id order.
    pub declined: Vec<PlayerId>,
}

/// Requests, grace times and the last fight between players.
#[derive(Debug, Clone, Default)]
pub(crate) struct TeamState {
    /// Standing requests by the asking player.
    pub requests: BTreeMap<PlayerId, TeamRequest>,
    /// Former teammates (lower id first) and the tick from which they may harm each other.
    pub grace: BTreeMap<(PlayerId, PlayerId), u64>,
    /// Pairs of players (lower id first) and the last tick one damaged the other.
    pub fights: BTreeMap<(PlayerId, PlayerId), u64>,
}

/// A pair in id order.
fn pair(a: PlayerId, b: PlayerId) -> (PlayerId, PlayerId) {
    (a.min(b), a.max(b))
}

impl World {
    /// Whether the setup lets players switch teams during the match (task 196).
    pub fn team_switching(&self) -> bool {
        !self.victory.options.fixed_teams
    }

    /// Sets the option that forbids switching teams during the match (task 196), before the
    /// first tick.
    pub fn set_fixed_teams(&mut self, fixed: bool) -> Result<(), SimError> {
        if self.tick != 0 {
            return Err(SimError::InvalidOptions);
        }
        self.victory.options.fixed_teams = fixed;
        Ok(())
    }

    /// A player's team.
    pub fn team_of(&self, player: PlayerId) -> Option<u32> {
        self.players.get(&player).map(|p| p.team)
    }

    /// The players of a team, nature left out, in id order.
    pub fn team_members(&self, team: u32) -> Vec<PlayerId> {
        self.players
            .values()
            .filter(|p| p.id != PlayerId(0) && p.team == team)
            .map(|p| p.id)
            .collect()
    }

    /// Ticks a request to join a team stands (`team.request_ticks`).
    pub fn team_request_ticks(&self) -> u64 {
        self.team_constant("team.request_ticks")
    }

    /// Ticks former teammates may not harm each other after a switch (`team.grace_ticks`).
    pub fn team_grace_ticks(&self) -> u64 {
        self.team_constant("team.grace_ticks")
    }

    fn team_constant(&self, key: &str) -> u64 {
        self.rules.constant(key).unwrap_or(0).max(0) as u64
    }

    /// Whether a player may give orders that answer for a team: playing or victorious.
    fn answers(&self, player: PlayerId) -> bool {
        player != PlayerId(0)
            && matches!(
                self.player_status(player),
                Some(PlayerStatus::Playing | PlayerStatus::Won)
            )
    }

    /// The members of `team` other than `asker` who may answer a request, in id order.
    fn answerers(&self, team: u32, asker: PlayerId) -> Vec<PlayerId> {
        self.team_members(team)
            .into_iter()
            .filter(|p| *p != asker && self.answers(*p))
            .collect()
    }

    /// Whether a request still stands at this tick: not expired, its player may still give
    /// orders, and someone of the team asked may still answer it who has not declined.
    fn request_stands(&self, request: &TeamRequest) -> bool {
        self.tick < request.tick.saturating_add(self.team_request_ticks())
            && self.answers(request.player)
            && self.team_of(request.player) != Some(request.team)
            && self
                .answerers(request.team, request.player)
                .iter()
                .any(|p| !request.declined.contains(p))
    }

    /// Every standing request, by asking player.
    pub fn team_requests(&self) -> impl Iterator<Item = &TeamRequest> {
        self.teams
            .requests
            .values()
            .filter(|r| self.request_stands(r))
    }

    /// The standing request `player` made, if any.
    pub fn team_request_of(&self, player: PlayerId) -> Option<&TeamRequest> {
        self.teams
            .requests
            .get(&player)
            .filter(|r| self.request_stands(r))
    }

    /// The standing requests to `player`'s team that it may answer (it has not declined them),
    /// by asking player.
    pub fn team_requests_to(&self, player: PlayerId) -> Vec<&TeamRequest> {
        let Some(team) = self.team_of(player) else {
            return Vec::new();
        };
        if !self.answers(player) {
            return Vec::new();
        }
        self.team_requests()
            .filter(|r| r.team == team && r.player != player && !r.declined.contains(&player))
            .collect()
    }

    /// The tick from which two former teammates may harm each other, while their grace time
    /// runs.
    pub fn grace_until(&self, a: PlayerId, b: PlayerId) -> Option<u64> {
        if self.teams.grace.is_empty() {
            return None;
        }
        self.teams
            .grace
            .get(&pair(a, b))
            .copied()
            .filter(|until| self.tick < *until)
    }

    /// Whether two players are former teammates whose grace time runs.
    pub(crate) fn in_grace(&self, a: PlayerId, b: PlayerId) -> bool {
        self.grace_until(a, b).is_some()
    }

    /// The last tick on which what one of two players owns damaged what the other owns.
    pub fn last_fight(&self, a: PlayerId, b: PlayerId) -> Option<u64> {
        self.teams.fights.get(&pair(a, b)).copied()
    }

    /// Remembers that `attacker` damaged what `victim` owns at `tick`; nature is left out.
    pub(crate) fn note_fight(&mut self, attacker: PlayerId, victim: PlayerId, tick: u64) {
        if attacker == victim || attacker == PlayerId(0) || victim == PlayerId(0) {
            return;
        }
        let last = self.teams.fights.entry(pair(attacker, victim)).or_default();
        *last = (*last).max(tick);
    }

    /// Whether `player` is in a team with someone else, and so may leave it.
    pub fn can_leave_team(&self, player: PlayerId) -> bool {
        self.team_of(player)
            .is_some_and(|team| self.team_members(team).len() > 1)
    }

    /// Checks and applies an order of task 196 at once: `request_team`, `accept_team`,
    /// `decline_team` or `leave_team`.
    pub(crate) fn submit_team(&mut self, command: Command) -> Result<OrderId, SimError> {
        if !self.rules.order_kinds.contains_key(&command.kind) {
            return Err(SimError::UnknownKind(command.kind));
        }
        if command.executor != EntityId(0)
            || command.subject.is_some()
            || command.target_entity.is_some()
            || command.target_pos.is_some()
        {
            return Err(SimError::WrongTargetShape);
        }
        let player = command.player;
        if player == PlayerId(0) || !self.players.contains_key(&player) {
            return Err(SimError::InvalidPlayer);
        }
        self.check_orders_open(player)?;
        if !self.team_switching() {
            return Err(SimError::TeamsFixed);
        }
        let number = || -> Result<u32, SimError> {
            command
                .text
                .as_deref()
                .and_then(|t| t.trim().parse::<u32>().ok())
                .ok_or(SimError::WrongTargetShape)
        };
        let own = self.team_of(player).expect("known player");
        match command.kind.as_str() {
            REQUEST_TEAM => {
                let team = number()?;
                if team == own {
                    return Err(SimError::AlreadyInTeam);
                }
                if team == 0 || self.answerers(team, player).is_empty() {
                    return Err(SimError::NoSuchTeam);
                }
                let id = self.take_order_id()?;
                let request = TeamRequest {
                    player,
                    team,
                    tick: self.tick,
                    declined: Vec::new(),
                };
                self.teams.requests.insert(player, request);
                Ok(id)
            }
            ACCEPT_TEAM | DECLINE_TEAM => {
                let asker = PlayerId(number()?);
                let request = self
                    .teams
                    .requests
                    .get(&asker)
                    .filter(|r| self.request_stands(r) && r.team == own && asker != player)
                    .ok_or(SimError::NoTeamRequest)?;
                if request.declined.contains(&player) {
                    return Err(SimError::NoTeamRequest);
                }
                let id = self.take_order_id()?;
                if command.kind == ACCEPT_TEAM {
                    self.move_to_team(asker, own);
                } else {
                    let request = self.teams.requests.get_mut(&asker).expect("checked");
                    let at = request
                        .declined
                        .binary_search(&player)
                        .unwrap_or_else(|i| i);
                    request.declined.insert(at, player);
                    let request = request.clone();
                    if !self.request_stands(&request) {
                        self.teams.requests.remove(&asker);
                    }
                }
                Ok(id)
            }
            LEAVE_TEAM => {
                if !self.can_leave_team(player) {
                    return Err(SimError::TeamOfOne);
                }
                let id = self.take_order_id()?;
                let alone = self.team_of_one(player);
                self.move_to_team(player, alone);
                Ok(id)
            }
            _ => Err(SimError::UnknownKind(command.kind)),
        }
    }

    /// Spends an order id on an order applied at once.
    fn take_order_id(&mut self) -> Result<OrderId, SimError> {
        let next = self
            .next_order_id
            .checked_add(1)
            .ok_or(SimError::IdExhausted)?;
        let id = OrderId(self.next_order_id);
        self.next_order_id = next;
        Ok(id)
    }

    /// The team a player who leaves its team gets: [`MAX_TEAMS`] + its id, as at setup, unless
    /// another player holds that number; then the first number above every team in use.
    fn team_of_one(&self, player: PlayerId) -> u32 {
        let wanted = MAX_TEAMS.saturating_add(player.0);
        if self
            .players
            .values()
            .all(|p| p.id == player || p.team != wanted)
        {
            return wanted;
        }
        self.players
            .values()
            .map(|p| p.team)
            .max()
            .unwrap_or(0)
            .saturating_add(1)
    }

    /// Puts `player` in `team`: its former teammates get the grace time with it, the grace
    /// between it and its new teammates ends, and its own request is gone.
    fn move_to_team(&mut self, player: PlayerId, team: u32) {
        let old = self.team_of(player).expect("known player");
        let until = self.tick.saturating_add(self.team_grace_ticks());
        for mate in self.team_members(old) {
            if mate != player && until > self.tick {
                self.teams.grace.insert(pair(player, mate), until);
            }
        }
        for mate in self.team_members(team) {
            self.teams.grace.remove(&pair(player, mate));
        }
        self.players.get_mut(&player).expect("known player").team = team;
        self.teams.requests.remove(&player);
    }

    /// Drops the requests that no longer stand and the grace times that ran out; at the start
    /// of a step, so nothing changes in a match without switches.
    pub(crate) fn settle_teams(&mut self) {
        if !self.teams.grace.is_empty() {
            let tick = self.tick;
            self.teams.grace.retain(|_, until| *until > tick);
        }
        if !self.teams.requests.is_empty() {
            let gone: Vec<PlayerId> = self
                .teams
                .requests
                .values()
                .filter(|r| !self.request_stands(r))
                .map(|r| r.player)
                .collect();
            for player in gone {
                self.teams.requests.remove(&player);
            }
        }
    }

    /// Requests in asking player order, for the hash and a save.
    pub(crate) fn raw_team_requests(&self) -> impl Iterator<Item = &TeamRequest> {
        self.teams.requests.values()
    }

    /// Grace times in pair order, for the hash and a save.
    pub(crate) fn raw_team_grace(&self) -> impl Iterator<Item = ((PlayerId, PlayerId), u64)> + '_ {
        self.teams.grace.iter().map(|(k, v)| (*k, *v))
    }
}
