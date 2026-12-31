// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The computer assistant (task 193): civilian and defense affairs a computer runs for the
//! person, each switched on and off at any time from a small panel under the caps block. The
//! panel also sets research and the ages, new cities, the pace (a difficulty's) and the reserve
//! of every resource the assistant leaves unspent.
//!
//! It runs on this machine only and gives the person's own ordinary orders through the order
//! sink (`rom_ai::Assistant`, AGENTS.md hard rule 3): standalone the world takes them at once,
//! in a network match they go to the server like clicks, and every machine applies them from
//! the journal. It leaves alone what the person ordered in the last game minute (heard from the
//! journal) and the person's control groups. It moves no camera and drives no HUD. Built with
//! the `assist` feature (on by default, free for everyone: docs/editions.md).
//!
//! In an open-world network match (task 261) the panel has a third row, "While I am away": the
//! same two affairs (and new cities), off by default, which the server's adviser runs for the
//! person while they are disconnected. The choice goes to the server (`AwayAdviser`), which
//! keeps it with the seat and tells it back when the person comes into the match.

use std::collections::BTreeSet;
use std::sync::Arc;

use rom_ai::{Assistant, Duties};
use rom_match::{Entry, Journal};
use rom_render::{HudAssist, HudToggle};
use rom_rules::Rules;
use rom_sim::{Command, EntityId, PlayerId, PlayerStatus, World};

use crate::selection::OrderSink;

/// The reserves the panel steps through, of every resource.
const RESERVES: [i64; 8] = [0, 100, 200, 500, 1_000, 2_000, 5_000, 10_000];
/// The event line when civilian affairs start waiting for a new city.
pub const WANTS_CITY: &str =
    "Assistant: no room for more farms, and wealth needs trade between cities. Allow new cities.";
/// Orders the assistant gave are matched against the journal for this many ticks (a network
/// match's journal comes back a few ticks later).
const GIVEN_TICKS: u64 = 600;

/// What the person set on the panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssistSettings {
    /// The affairs switched on.
    pub duties: Duties,
    /// `ai_difficulty.key` whose pace the assistant keeps.
    pub pace: String,
    /// The amount of every resource the assistant does not spend.
    pub reserve: i64,
    /// Only the title of the panel is shown.
    pub folded: bool,
    /// An open-world network match (task 261): what the server's adviser runs while the person
    /// is away; `None` elsewhere (the row is not shown).
    pub away: Option<rom_net::AwayAdviser>,
}

impl Default for AssistSettings {
    fn default() -> Self {
        Self {
            duties: Duties::default(),
            pace: crate::computer::Spec::default().difficulty,
            reserve: 0,
            folded: false,
            away: None,
        }
    }
}

/// What a toggle of the panel does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssistAction {
    /// Civilian affairs on or off.
    Civilian,
    /// Research and the ages too, or not.
    Research,
    /// New cities too, or not.
    Cities,
    /// Defense affairs on or off.
    Defense,
    /// The next pace, slowest after fastest.
    Pace,
    /// The next reserve, none after the largest.
    Reserve,
    /// While away (task 261): the server's adviser runs civilian affairs, or not.
    AwayCivilian,
    /// While away: new cities too, or not.
    AwayCities,
    /// While away: the server's adviser runs defence affairs, or not.
    AwayDefense,
}

impl AssistAction {
    /// Whether it sets what the server's adviser runs while the person is away (task 261).
    pub fn away(self) -> bool {
        matches!(
            self,
            AssistAction::AwayCivilian | AssistAction::AwayCities | AssistAction::AwayDefense
        )
    }
}

/// The difficulty rows in rank order: the paces the panel offers.
fn paces(rules: &Rules) -> Vec<(&str, &str)> {
    let mut rows: Vec<_> = rules.ai_difficulties.values().collect();
    rows.sort_by_key(|d| (d.rank, d.key.as_str()));
    rows.into_iter()
        .map(|d| (d.key.as_str(), d.name.as_str()))
        .collect()
}

fn on_off(on: bool) -> &'static str {
    if on { "ON" } else { "OFF" }
}

fn yes_no(on: bool) -> &'static str {
    if on { "YES" } else { "NO" }
}

impl AssistSettings {
    /// The pace's name as the panel shows it.
    fn pace_name(&self, rules: &Rules) -> String {
        rules
            .ai_difficulties
            .get(&self.pace)
            .map_or_else(|| self.pace.clone(), |d| d.name.clone())
    }

    /// Applies a toggle; returns the event line.
    pub fn press(&mut self, action: AssistAction, rules: &Rules) -> String {
        let d = &mut self.duties;
        match action {
            AssistAction::Civilian => {
                d.civilian = !d.civilian;
                format!(
                    "Civilian affairs assistant {}",
                    on_off(d.civilian).to_lowercase()
                )
            }
            AssistAction::Research => {
                d.research = !d.research;
                format!(
                    "The assistant {} research and the ages",
                    if d.research { "runs" } else { "leaves you" }
                )
            }
            AssistAction::Cities => {
                d.cities = !d.cities;
                format!(
                    "The assistant {} new cities",
                    if d.cities { "may found" } else { "founds no" }
                )
            }
            AssistAction::Defense => {
                d.defense = !d.defense;
                format!(
                    "Defense affairs assistant {}",
                    on_off(d.defense).to_lowercase()
                )
            }
            AssistAction::Pace => {
                let paces = paces(rules);
                let at = paces.iter().position(|(key, _)| *key == self.pace);
                if let Some((key, _)) = at
                    .map_or(paces.first(), |i| paces.get((i + 1) % paces.len()))
                    .copied()
                {
                    self.pace = key.to_owned();
                }
                format!("The assistant's pace: {}", self.pace_name(rules))
            }
            AssistAction::Reserve => {
                let next = RESERVES
                    .iter()
                    .copied()
                    .find(|r| *r > self.reserve)
                    .unwrap_or(0);
                self.reserve = next;
                format!("The assistant keeps {next} of every resource")
            }
            AssistAction::AwayCivilian | AssistAction::AwayCities | AssistAction::AwayDefense => {
                let away = self.away.get_or_insert_with(Default::default);
                match action {
                    AssistAction::AwayCivilian => away.civilian = !away.civilian,
                    AssistAction::AwayCities => away.new_cities = !away.new_cities,
                    _ => away.defence = !away.defence,
                }
                away_line(*away)
            }
        }
    }

    /// The panel, and the action of each toggle in order.
    pub fn panel(&self, rules: &Rules) -> (HudAssist, Vec<AssistAction>) {
        let d = self.duties;
        let title = if self.folded {
            let away = match self.away {
                Some(away) if away.any() => " · AWAY ADVISER ON",
                _ => "",
            };
            format!(
                "ASSISTANT · CIVIL {} · DEFENSE {}{away}",
                on_off(d.civilian),
                on_off(d.defense)
            )
        } else {
            "ASSISTANT".to_owned()
        };
        if self.folded {
            return (
                HudAssist {
                    title,
                    folded: true,
                    rows: Vec::new(),
                },
                Vec::new(),
            );
        }
        let toggle = |label: &str, value: String, on: bool| HudToggle {
            label: label.to_owned(),
            value,
            on,
        };
        let mut rows = vec![
            vec![
                toggle("Civilian", on_off(d.civilian).into(), d.civilian),
                toggle("Research", yes_no(d.research).into(), d.research),
                toggle("New cities", yes_no(d.cities).into(), d.cities),
            ],
            vec![
                toggle("Defense", on_off(d.defense).into(), d.defense),
                toggle("Pace", self.pace_name(rules).to_uppercase(), false),
                toggle("Reserve", self.reserve.to_string(), false),
            ],
        ];
        let mut actions = vec![
            AssistAction::Civilian,
            AssistAction::Research,
            AssistAction::Cities,
            AssistAction::Defense,
            AssistAction::Pace,
            AssistAction::Reserve,
        ];
        // What the server's adviser runs while the person is away (an open world, task 261).
        if let Some(away) = self.away {
            rows.push(vec![
                toggle(
                    "While I am away",
                    format!("CIVIL {}", on_off(away.civilian)),
                    away.civilian,
                ),
                toggle(
                    "New cities",
                    yes_no(away.new_cities).into(),
                    away.new_cities,
                ),
                toggle("Defense", on_off(away.defence).into(), away.defence),
            ]);
            actions.extend([
                AssistAction::AwayCivilian,
                AssistAction::AwayCities,
                AssistAction::AwayDefense,
            ]);
        }
        (
            HudAssist {
                title,
                folded: false,
                rows,
            },
            actions,
        )
    }
}

/// The event line for what the server's adviser runs while the person is away (task 261).
pub fn away_line(away: rom_net::AwayAdviser) -> String {
    if away.any() {
        format!(
            "While you are away the server's adviser runs: {}",
            away.describe()
        )
    } else {
        "While you are away nothing plays your domain".to_owned()
    }
}

/// The panel on the simulation thread: what the person set, whether it is shown and what each
/// toggle shown last does.
#[derive(Debug, Default)]
pub struct AssistPanel {
    /// What the person set.
    pub settings: AssistSettings,
    /// The match has an assistant for the person (no autopilot plays the seat).
    pub shown: bool,
    /// The action of each toggle, in panel order.
    pub actions: Vec<AssistAction>,
    /// Civilian affairs wait for a new city the person has not allowed.
    pub wants_city: bool,
    /// The person changed the away adviser's affairs (task 261): to be told to the server.
    pub away_changed: bool,
}

impl AssistPanel {
    /// Puts the panel in the HUD while the person plays, and keeps what its toggles do.
    pub fn fill(&mut self, world: &World, me: PlayerId, hud: &mut rom_render::HudSnapshot) {
        let plays = matches!(
            world.player_status(me),
            Some(PlayerStatus::Playing | PlayerStatus::Won)
        );
        if !self.shown || !plays {
            self.actions.clear();
            return;
        }
        let (mut panel, actions) = self.settings.panel(world.rules());
        if self.wants_city && !panel.folded {
            panel.title.push_str(" · TOWN FULL: ALLOW NEW CITIES");
        }
        hud.assist = Some(panel);
        self.actions = actions;
    }
}

/// The assistant on the simulation thread.
#[derive(Debug)]
pub struct AssistRunner {
    me: PlayerId,
    rules: Arc<Rules>,
    seed: u64,
    /// Made the first time an affair is switched on.
    assistant: Option<Assistant>,
    /// The orders it gave, with their tick, until they are found in a journal.
    given: Vec<(u64, Command)>,
}

impl AssistRunner {
    /// A runner for `me`; `seed` seeds the assistant's random generator.
    pub fn new(rules: &Arc<Rules>, me: PlayerId, seed: u64) -> Self {
        Self {
            me,
            rules: Arc::clone(rules),
            seed,
            assistant: None,
            given: Vec::new(),
        }
    }

    /// Applies the settings, and on a tick it thinks gives its orders through `sink`; call
    /// before the world steps. `reserved` gives the person's control groups. Returns the
    /// orders it gave.
    pub fn turn(
        &mut self,
        settings: &AssistSettings,
        sink: &mut OrderSink<'_>,
        reserved: impl FnOnce() -> BTreeSet<EntityId>,
    ) -> Vec<Command> {
        if self.assistant.is_none() && settings.duties.any() {
            let spec = crate::computer::Spec::default();
            match Assistant::new(
                Arc::clone(&self.rules),
                self.me,
                &spec.profile,
                &settings.pace,
                self.seed,
            ) {
                Ok(assistant) => self.assistant = Some(assistant),
                Err(error) => crate::edition::report!("the assistant: {error}"),
            }
        }
        let Some(assistant) = self.assistant.as_mut() else {
            return Vec::new();
        };
        if assistant.duties() != settings.duties {
            assistant.set_duties(settings.duties);
        }
        if assistant.pace() != settings.pace
            && let Err(error) = assistant.set_pace(&settings.pace)
        {
            crate::edition::report!("the assistant: {error}");
        }
        assistant.set_reserve(settings.reserve);
        let tick = sink.tick();
        if !assistant.thinks_at(tick) {
            return Vec::new();
        }
        let commands = assistant.think(sink, tick, &reserved());
        for command in &commands {
            match sink.submit(command.clone()) {
                Ok(()) => assistant.accepted(),
                Err(error) => assistant.rejected(command, &error, tick),
            }
            self.given.push((tick, command.clone()));
        }
        commands
    }

    /// Whether the assistant is stuck for want of a new city the person has not allowed.
    pub fn wants_city(&self) -> bool {
        self.assistant.as_ref().is_some_and(Assistant::wants_city)
    }

    /// Reads a tick's journal: the person's orders in it are heard (their executors are left
    /// alone for a minute); the assistant's own are recognised and passed over.
    pub fn heard(&mut self, journal: &Journal) {
        let tick = journal.tick;
        self.given
            .retain(|(at, _)| tick < at.saturating_add(GIVEN_TICKS));
        let Some(assistant) = self.assistant.as_mut() else {
            return;
        };
        for entry in &journal.entries {
            let Entry::Order(command) = entry else {
                continue;
            };
            if command.player != self.me {
                continue;
            }
            match self.given.iter().position(|(_, c)| c == command) {
                Some(i) => {
                    self.given.remove(i);
                }
                None => assistant.heard(command, tick),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::selection::PLAYER;
    use rom_match::{ComputerPlayers, MatchCore};

    /// Plays a seat with civilian and defense affairs on, through a match leader; a follower
    /// fed only the leader's journals ends in the same world.
    #[test]
    fn an_assisted_match_replays_from_its_journal() {
        let (_, game) = crate::match_setup::universe_game_for_tests();
        let (_, twin) = crate::match_setup::universe_game_for_tests();
        let rules = Arc::clone(game.world.rules());
        let mut follower = MatchCore::follower(twin.world, None);
        let mut leader = MatchCore::new(game.world, ComputerPlayers::empty(), None);
        let mut runner = AssistRunner::new(&rules, PLAYER, 5);
        let mut settings = AssistSettings::default();
        settings.press(AssistAction::Civilian, &rules);
        settings.press(AssistAction::Defense, &rules);
        let mut given = 0;
        for _ in 0..3_600 {
            given += runner
                .turn(
                    &settings,
                    &mut OrderSink::Lead(leader.world_mut()),
                    BTreeSet::new,
                )
                .len();
            let journal = leader.lead(Vec::new()).journal;
            runner.heard(&journal);
            follower.follow(&journal).expect("in step");
        }
        assert!(given > 0, "the assistant gave no order");
        assert!(runner.given.is_empty(), "orders not found in the journal");
        assert!(
            runner
                .assistant
                .as_ref()
                .unwrap()
                .hands_off(leader.world().tick(), &BTreeSet::new())
                .is_empty(),
            "the assistant's own orders were taken for the person's"
        );
        assert_eq!(leader.world().hash(), follower.world().hash());
    }

    /// The person's orders in the journal are heard; switching off stops the orders at once.
    #[test]
    fn the_person_is_heard_and_off_means_off() {
        let (_, game) = crate::match_setup::universe_game_for_tests();
        let rules = Arc::clone(game.world.rules());
        let mut leader = MatchCore::new(game.world, ComputerPlayers::empty(), None);
        let mut runner = AssistRunner::new(&rules, PLAYER, 5);
        let mut settings = AssistSettings::default();
        settings.press(AssistAction::Civilian, &rules);
        let builder = leader
            .world()
            .entities()
            .find(|e| e.owner == PLAYER && rules.entity_types[&e.type_id].builder.is_some())
            .map(|e| e.id)
            .unwrap();
        let walk = Command {
            player: PLAYER,
            executor: builder,
            kind: "move".into(),
            subject: None,
            target_entity: None,
            target_pos: leader.world().entity(builder).map(|e| e.pos),
            queue: false,
            text: None,
            facing: None,
        };
        let mut given = 0;
        for tick in 0..1_000 {
            if tick == 10 {
                leader.world_mut().submit(walk.clone()).unwrap();
            }
            let orders = runner.turn(
                &settings,
                &mut OrderSink::Lead(leader.world_mut()),
                BTreeSet::new,
            );
            assert!(
                tick <= 10 || orders.iter().all(|c| c.executor != builder),
                "the worker the person ordered was taken"
            );
            given += orders.len();
            let journal = leader.lead(Vec::new()).journal;
            runner.heard(&journal);
        }
        assert!(given > 0);
        let tick = leader.world().tick();
        let assistant = runner.assistant.as_ref().unwrap();
        assert!(
            assistant
                .hands_off(tick, &BTreeSet::new())
                .contains(&builder)
        );
        assert!(
            !assistant
                .hands_off(tick + 1_200, &BTreeSet::new())
                .contains(&builder)
        );
        settings.press(AssistAction::Civilian, &rules);
        for _ in 0..1_200 {
            let orders = runner.turn(
                &settings,
                &mut OrderSink::Lead(leader.world_mut()),
                BTreeSet::new,
            );
            assert!(orders.is_empty(), "an order after switching off");
            leader.lead(Vec::new());
        }
    }

    /// The panel's toggles step through their values; the pace through the difficulties.
    #[test]
    fn the_panel_steps_through_its_values() {
        let rules = crate::terrain::load_rules().unwrap();
        let mut settings = AssistSettings::default();
        let (panel, actions) = settings.panel(&rules);
        assert_eq!(panel.rows.len(), 2);
        assert_eq!(actions.len(), 6);
        assert!(panel.rows.iter().flatten().all(|t| !t.on));
        settings.press(AssistAction::Civilian, &rules);
        assert!(settings.duties.civilian);
        assert!(settings.panel(&rules).0.rows[0][0].on);
        let start = settings.pace.clone();
        let mut seen = BTreeSet::new();
        for _ in 0..rules.ai_difficulties.len() {
            settings.press(AssistAction::Pace, &rules);
            seen.insert(settings.pace.clone());
        }
        assert_eq!(settings.pace, start);
        assert_eq!(seen.len(), rules.ai_difficulties.len());
        for _ in 0..RESERVES.len() {
            settings.press(AssistAction::Reserve, &rules);
        }
        assert_eq!(settings.reserve, 0);
        settings.folded = true;
        let (folded, actions) = settings.panel(&rules);
        assert!(folded.rows.is_empty() && actions.is_empty());
        assert!(folded.title.contains("CIVIL ON"));
    }

    /// An open world's panel (task 261) has the "While I am away" row, every affair off; its
    /// toggles set what the server's adviser runs and are told apart from the others.
    #[test]
    fn the_away_row_sets_what_the_server_runs() {
        let rules = crate::terrain::load_rules().unwrap();
        let mut settings = AssistSettings {
            away: Some(rom_net::AwayAdviser::default()),
            ..AssistSettings::default()
        };
        let (panel, actions) = settings.panel(&rules);
        assert_eq!(panel.rows.len(), 3);
        assert_eq!(panel.rows[2][0].label, "While I am away");
        assert!(panel.rows[2].iter().all(|t| !t.on));
        assert_eq!(actions.len(), 9);
        assert_eq!(actions.iter().filter(|a| a.away()).count(), 3);
        let line = settings.press(AssistAction::AwayCivilian, &rules);
        assert!(line.contains("civilian"), "{line}");
        settings.press(AssistAction::AwayDefense, &rules);
        assert_eq!(
            settings.away,
            Some(rom_net::AwayAdviser {
                civilian: true,
                defence: true,
                new_cities: false,
            })
        );
        // The person's own assistant is untouched.
        assert!(!settings.duties.any());
        assert!(settings.panel(&rules).0.rows[2][0].on);
        settings.folded = true;
        assert!(settings.panel(&rules).0.title.contains("AWAY ADVISER ON"));
    }
}
