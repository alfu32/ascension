// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The away adviser of an open world (task 261): while a person who opted in is away, the
//! server's leader runs the assistant of task 193 (`rom_ai::Assistant`) for their player with
//! the affairs they chose, at the pace of the easiest computer player.
//!
//! It gives ordinary orders of that player through `World::submit` between two steps, so the
//! leader journals them like anyone's and every follower replays them (AGENTS.md hard rules 1
//! and 3). Nothing plays a player who did not opt in. While the person is present the
//! assistant gives nothing; it only hears their orders, so what they ordered in the last game
//! minute is left alone once they go.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use rom_ai::{Assistant, Duties};
use rom_rules::Rules;
use rom_sim::{Command, PlayerId, World};

use crate::protocol::AwayAdviser;

/// One held seat of an open world as the advisers see it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AwaySeat {
    /// The seat's player.
    pub player: PlayerId,
    /// The affairs its person opted in to.
    pub choice: AwayAdviser,
    /// Its person is away (held and not connected).
    pub away: bool,
}

/// What the advisers did during one tick.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AdviceReport {
    /// Orders the world accepted.
    pub orders: u32,
    /// Orders the world refused.
    pub rejected: u32,
    /// What went wrong making an adviser, in words.
    pub problems: Vec<String>,
}

/// The advisers of an open world's away players, on the leader only.
#[derive(Debug)]
pub struct AwayAdvisers {
    rules: Arc<Rules>,
    seed: u64,
    pace: String,
    advisers: BTreeMap<PlayerId, Assistant>,
    /// Players no adviser could be made for (the rules lack the profile or the pace).
    broken: BTreeSet<PlayerId>,
}

/// The `ai_difficulty` key of the easiest computer player: the lowest rank.
pub fn easiest_pace(rules: &Rules) -> String {
    rules
        .ai_difficulties
        .values()
        .min_by_key(|d| (d.rank, d.key.as_str()))
        .map_or_else(|| rom_match::DEFAULT_SPEC.1.to_owned(), |d| d.key.clone())
}

impl AwayAdvisers {
    /// No adviser yet; `seed` seeds each one's random generator (with its player).
    pub fn new(rules: Arc<Rules>, seed: u64) -> Self {
        let pace = easiest_pace(&rules);
        Self {
            rules,
            seed,
            pace,
            advisers: BTreeMap::new(),
            broken: BTreeSet::new(),
        }
    }

    /// The difficulty whose pace the advisers keep.
    pub fn pace(&self) -> &str {
        &self.pace
    }

    /// Whether `player` has an adviser that runs affairs now.
    pub fn advising(&self, player: PlayerId) -> bool {
        self.advisers.get(&player).is_some_and(|a| a.duties().any())
    }

    /// The leader's advisers for this tick; call between two steps, before the tick's other
    /// inputs. A seat that opted in has an adviser; it runs the chosen affairs while its person
    /// is away and nothing while they are present. Seats left out, or that opted out, lose
    /// theirs. Orders go through `World::submit` as the player's own.
    pub fn advise(&mut self, world: &mut World, seats: &[AwaySeat]) -> AdviceReport {
        let mut report = AdviceReport::default();
        let mut wanted: Vec<AwaySeat> = seats.iter().copied().filter(|s| s.choice.any()).collect();
        wanted.sort_by_key(|s| s.player);
        self.advisers
            .retain(|player, _| wanted.iter().any(|s| s.player == *player));
        self.broken
            .retain(|player| wanted.iter().any(|s| s.player == *player));
        let tick = world.tick();
        for seat in wanted {
            if self.broken.contains(&seat.player) {
                continue;
            }
            let assistant = match self.advisers.entry(seat.player) {
                std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
                std::collections::btree_map::Entry::Vacant(entry) => match Assistant::new(
                    Arc::clone(&self.rules),
                    seat.player,
                    rom_match::DEFAULT_SPEC.0,
                    &self.pace,
                    self.seed ^ u64::from(seat.player.0).wrapping_mul(0x9E37_79B9_7F4A_7C15),
                ) {
                    Ok(assistant) => entry.insert(assistant),
                    Err(error) => {
                        self.broken.insert(seat.player);
                        report.problems.push(format!(
                            "no away adviser for player {}: {error}",
                            seat.player.0
                        ));
                        continue;
                    }
                },
            };
            let duties = if seat.away {
                seat.choice.duties()
            } else {
                Duties::default()
            };
            if assistant.duties() != duties {
                assistant.set_duties(duties);
            }
            if !assistant.thinks_at(tick) {
                continue;
            }
            for command in assistant.think(world, tick, &BTreeSet::new()) {
                match world.submit(command.clone()) {
                    Ok(_) => {
                        assistant.accepted();
                        report.orders += 1;
                    }
                    Err(error) => {
                        assistant.rejected(&command, &error, tick);
                        report.rejected += 1;
                    }
                }
            }
        }
        report
    }

    /// An order the person gave at `tick` while present: its executor is left alone for a game
    /// minute.
    pub fn heard(&mut self, command: &Command, tick: u64) {
        if let Some(assistant) = self.advisers.get_mut(&command.player) {
            assistant.heard(command, tick);
        }
    }

    /// Drops `player`'s adviser (another person holds the seat now).
    pub fn forget(&mut self, player: PlayerId) {
        self.advisers.remove(&player);
        self.broken.remove(&player);
    }
}
