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
use rom_sim::{Command, PlayerId, World};

use crate::computer::Spec;
use crate::selection::OrderSink;

/// A brain that plays one seat of this machine.
#[derive(Debug)]
pub struct Autopilot {
    brain: Brain,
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
        .map(|brain| Self { brain })
        .map_err(|error| format!("autopilot {spec}: {error}"))
    }

    /// Asks the brain for this tick's orders without giving them (the HUD driver plays them);
    /// each is taken as accepted.
    pub fn think(&mut self, world: &World) -> Vec<Command> {
        let tick = world.tick();
        if !self.brain.thinks_at(tick) {
            return Vec::new();
        }
        let commands = self.brain.think(world, tick);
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
        let commands = self.brain.think(sink, tick);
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
}
