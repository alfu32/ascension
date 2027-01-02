// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Curfew (task 184): hours of a weekly roster in which no player may harm another.
//!
//! The simulation never reads a clock. The match's leader compares the roster with its own UTC
//! clock and switches the curfew on or off with a host entry ([`World::set_curfew`]), which is
//! journalled and saved like an order, so every follower, replay and loaded save agrees. The
//! roster itself is a setup option kept with the match options for the leader and the views.
//!
//! While a curfew is in force, between two players (the neutral player's animals excepted):
//! attack, ground-attack and ability orders on another player are refused; nothing chooses a
//! target of another player, and an attack under way ends; hits, splashes, mines and
//! a jump inhibitor's blow do another player no harm, projectiles already in flight included; no
//! city is taken and a siege or the hold of a taken capital waits. Everything else goes on.

use crate::{Command, PlayerId, SimError, World};

impl World {
    /// Sets the setup's curfew roster (task 184), before the first tick. The simulation keeps
    /// the text for the match's leader and the views; the match core checks its syntax.
    pub fn set_curfew_roster(&mut self, roster: &str) -> Result<(), SimError> {
        if self.tick != 0 {
            return Err(SimError::InvalidOptions);
        }
        self.victory.options.curfew = roster.to_owned();
        Ok(())
    }

    /// Replaces the curfew roster during play (task 188): the leader's host entry, between two
    /// ticks, journalled like the curfew's switch so that every follower, replay and save holds
    /// the same roster. The match core checks its syntax; the switch follows by the clock.
    pub fn change_curfew_roster(&mut self, roster: &str) {
        self.victory.options.curfew = roster.to_owned();
    }

    /// The curfew roster in force (the setup's, or the one a host entry put in its place);
    /// empty when the match has none.
    pub fn curfew_roster(&self) -> &str {
        &self.victory.options.curfew
    }

    /// Whether a curfew is in force.
    pub fn curfew(&self) -> bool {
        self.curfew
    }

    /// Switches the curfew on or off: the leader's host entry, between two ticks, journalled
    /// so that every follower switches at the same point. Switching to the state in force does
    /// nothing.
    pub fn set_curfew(&mut self, on: bool) {
        self.curfew = on;
    }

    /// Whether what `attacker` owns may harm what `victim` owns now: enemies, not two players
    /// while a curfew is in force, and neither of them suspended (task 264). The neutral
    /// player's animals may otherwise always be hunted and always fight back.
    pub fn may_harm(&self, attacker: PlayerId, victim: PlayerId) -> bool {
        self.enemies(attacker, victim) && !self.spared(attacker, victim)
    }

    /// Whether the curfew stands between two owners (it is in force and both are players), or
    /// a suspension does (task 264: either of them is suspended, animals' owner included).
    pub(crate) fn spared(&self, a: PlayerId, b: PlayerId) -> bool {
        (self.curfew && self.is_player(a) && self.is_player(b))
            || (!self.suspended.is_empty()
                && (self.suspended.contains(&a) || self.suspended.contains(&b)))
    }

    /// Whether `id` is a player rather than the neutral owner of the animals.
    fn is_player(&self, id: PlayerId) -> bool {
        self.players
            .get(&id)
            .is_some_and(|p| !(id == PlayerId(0) && p.team == 0))
    }

    /// Refuses, during a curfew, the orders that would harm another player: an attack on
    /// another player's unit or building, an ability aimed at one, and any shot at the ground.
    /// Task 264: an attack or an ability aimed at a suspended enemy's unit or building is
    /// refused at any time.
    pub(crate) fn validate_curfew(&self, command: &Command) -> Result<(), SimError> {
        if !self.suspended.is_empty()
            && matches!(command.kind.as_str(), "attack" | "ability")
            && command
                .target_entity
                .and_then(|id| self.entity(id))
                .is_some_and(|t| {
                    self.suspended.contains(&t.owner) && self.enemies(command.player, t.owner)
                })
        {
            return Err(SimError::SuspendedTarget);
        }
        if !self.curfew {
            return Ok(());
        }
        let on_player = command
            .target_entity
            .and_then(|id| self.entity(id))
            .is_some_and(|t| {
                self.enemies(command.player, t.owner) && self.spared(command.player, t.owner)
            });
        match command.kind.as_str() {
            "attack" | "ability" if on_player => Err(SimError::Curfew),
            "attack_ground" => Err(SimError::Curfew),
            _ => Ok(()),
        }
    }
}
