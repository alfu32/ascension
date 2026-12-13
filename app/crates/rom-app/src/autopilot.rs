// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The autopilot (task 198): a computer player's brain playing this machine's own seat.
//!
//! It is a thin wrapper over `rom_ai::Brain`. Each tick, before the world steps, the brain
//! thinks on the world this machine sees and its orders go through the person's own order sink
//! (`OrderSink::submit`): in a standalone match the world takes or refuses them at once, in a
//! network match they are sent to the server like clicks and the server's journal applies them
//! (AGENTS.md hard rule 3). Nothing here touches simulation state.

use std::sync::Arc;

use rom_ai::Brain;
use rom_rules::Rules;
use rom_sim::{Command, PlayerId, Side, World};

use crate::computer::Spec;
use crate::selection::OrderSink;

/// The autopilot's movie options (task 248), each the brain's own option of that name; all off
/// by default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Showcase {
    /// `--autopilot-garrison-outside`: soldiers' buildings and forts outside the cities.
    pub garrison_outside: bool,
    /// `--autopilot-walls`: walls with gates and towers round the capital.
    pub city_walls: bool,
    /// `--autopilot-air-patrol`: aircraft patrolling over the capital.
    pub air_patrol: bool,
    /// `--autopilot-sea-patrol`: warships patrolling the water nearest the capital.
    pub sea_patrol: bool,
}

/// A brain that plays one seat of this machine.
#[derive(Debug)]
pub struct Autopilot {
    brain: Brain,
    /// The side taken on ascending, whatever the brain's own choice (task 240).
    side: Option<Side>,
}

impl Autopilot {
    /// A brain of `spec` for `player`; `seed` seeds its own random generator.
    pub fn new(
        rules: &Arc<Rules>,
        player: PlayerId,
        spec: &Spec,
        seed: u64,
    ) -> Result<Self, String> {
        Brain::new(
            Arc::clone(rules),
            player,
            &spec.profile,
            &spec.difficulty,
            seed,
        )
        .map(|brain| Self { brain, side: None })
        .map_err(|error| format!("autopilot {spec}: {error}"))
    }

    /// Takes `side` on ascending (`--autopilot-side`): the brain's choice of path, an ordinary
    /// `ascend_good` or `ascend_evil` order, is made the order of that side; its avatar stays
    /// the brain's choice. `None` leaves the brain's own choice.
    pub fn with_side(mut self, side: Option<Side>) -> Self {
        self.side = side;
        self
    }

    /// Keeps the brain's cities at least `spacing` milli-tiles apart (`--autopilot-city-spacing`,
    /// task 245), strictly when `strict` (`--autopilot-city-spacing-strict`): the brain's own
    /// options of task 241. `None` leaves the rules' spacing.
    pub fn with_city_spacing(mut self, spacing: Option<i64>, strict: bool) -> Self {
        self.brain.set_city_spacing(spacing);
        self.brain.set_city_spacing_strict(strict);
        self
    }

    /// Turns on the brain's movie options (task 248): the soldiers' buildings round a fort
    /// outside the cities, walls round the capital, and aircraft and warships on patrol.
    pub fn with_showcase(mut self, show: Showcase) -> Self {
        self.brain.set_garrison_outside(show.garrison_outside);
        self.brain.set_city_walls(show.city_walls);
        self.brain.set_air_patrol(show.air_patrol);
        self.brain.set_sea_patrol(show.sea_patrol);
        self
    }

    /// The brain's order that chooses a path, turned to the side asked for.
    fn choose(&self, mut commands: Vec<Command>) -> Vec<Command> {
        if let Some(side) = self.side {
            for command in &mut commands {
                if Side::of_order(&command.kind).is_some() {
                    command.kind = side.order_kind().into();
                }
            }
        }
        commands
    }

    /// Asks the brain for this tick's orders without giving them (the HUD driver plays them);
    /// each is taken as accepted.
    pub fn think(&mut self, world: &World) -> Vec<Command> {
        let tick = world.tick();
        if !self.brain.thinks_at(tick) {
            return Vec::new();
        }
        let thought = self.brain.think(world, tick);
        let commands = self.choose(thought);
        for _ in &commands {
            self.brain.accepted();
        }
        commands
    }

    /// Asks the brain for this tick's orders and gives them through `sink`; call before the
    /// world steps. Returns the orders it gave (for the narration).
    pub fn turn(&mut self, sink: &mut OrderSink<'_>) -> Vec<Command> {
        let tick = sink.tick();
        if !self.brain.thinks_at(tick) {
            return Vec::new();
        }
        let thought = self.brain.think(sink, tick);
        let commands = self.choose(thought);
        for command in &commands {
            match sink.submit(command.clone()) {
                Ok(()) => self.brain.accepted(),
                Err(error) => self.brain.rejected(command, &error, tick),
            }
        }
        commands
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::selection::PLAYER;

    /// The autopilot gives only ordinary orders, and two runs end in the same world.
    #[test]
    fn the_autopilot_plays_a_seat_and_replays_alike() {
        let play = || {
            let (_, mut game) = crate::match_setup::universe_game_for_tests();
            let rules = Arc::clone(game.world.rules());
            let spec = Spec::parse("balanced:easiest").unwrap();
            let mut pilot = Autopilot::new(&rules, PLAYER, &spec, 5).unwrap();
            let mut given = 0;
            for _ in 0..2_400 {
                given += pilot.turn(&mut OrderSink::Lead(&mut game.world)).len();
                game.world.step();
            }
            (given, game.world.hash())
        };
        let (given, hash) = play();
        assert!(given > 0, "the autopilot gave no order");
        assert_eq!(play(), (given, hash));
        let rules = Arc::new(crate::terrain::load_rules().unwrap());
        assert!(Autopilot::new(&rules, PLAYER, &Spec::parse("nobody").unwrap(), 5).is_err());
    }

    /// The brain's choice of path becomes the side asked for; every other order is left alone.
    #[test]
    fn the_asked_side_replaces_the_brains_choice() {
        let rules = Arc::new(crate::terrain::load_rules().unwrap());
        let spec = Spec::parse("balanced:easiest").unwrap();
        let order = |kind: &str| Command {
            player: PLAYER,
            executor: rom_sim::EntityId(0),
            kind: kind.into(),
            subject: None,
            target_entity: None,
            target_pos: None,
            queue: false,
            text: None,
            facing: None,
        };
        let given = vec![order(Side::Good.order_kind()), order("move")];
        let pilot = Autopilot::new(&rules, PLAYER, &spec, 5).unwrap();
        let kinds = |pilot: &Autopilot| -> Vec<String> {
            pilot
                .choose(given.clone())
                .into_iter()
                .map(|c| c.kind.to_string())
                .collect()
        };
        assert_eq!(kinds(&pilot), [Side::Good.order_kind(), "move"]);
        let evil = pilot.with_side(Some(Side::Evil));
        assert_eq!(kinds(&evil), [Side::Evil.order_kind(), "move"]);
    }
}
