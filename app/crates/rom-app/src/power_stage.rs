// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The stage for ascended powers (task 240): the autopilot's power orders (terraform, create a
//! body or a star, destroy a city, a planet or a star system, place a stellarator) are not given
//! at once. Each one is held while the camera director goes to its target, and is given after
//! the camera has stayed there a moment, so the movie shows the place before and after the
//! power acts. The order itself is the brain's own, given through the ordinary sink; only its
//! moment moves, by seconds of wall time. An order that waits too long is given anyway.

use std::time::{Duration, Instant};

use rom_sim::{Command, PlayerId, Pos, World};

use crate::camera_director::{Director, Request};
use crate::narration::Mood;

/// The longest a power order is held for the camera.
const LONGEST: Duration = Duration::from_secs(45);

/// Whether `kind` is a power of the ascended played for the camera.
pub fn is_power(kind: &str) -> bool {
    rom_sim::is_destruction(kind)
        || matches!(
            kind,
            rom_sim::CREATE_BODY | rom_sim::CREATE_STAR | rom_sim::PLACE_STELLARATOR | "bring_life"
        )
}

#[derive(Debug)]
struct Held {
    id: u64,
    command: Command,
    since: Instant,
}

/// Power orders waiting for the camera.
#[derive(Debug, Default)]
pub struct PowerStage {
    held: Vec<Held>,
    next: u64,
}

/// Where a power order acts, and the words that go with the shot.
fn scene(world: &World, me: PlayerId, command: &Command) -> Option<(Pos, &'static str, Mood)> {
    let at = command
        .target_entity
        .and_then(|id| world.entity(id))
        .map(|e| e.pos)
        .or(command.target_pos)
        .or_else(|| {
            world
                .avatar(me)
                .and_then(|id| world.entity(id))
                .map(|e| e.pos)
        })?;
    let (line, mood) = match command.kind.as_str() {
        rom_sim::DESTROY_CITY => ("Behold the city I will destroy.", Mood::Alarmed),
        rom_sim::DESTROY_PLANET => ("This world will end by my hand.", Mood::Alarmed),
        rom_sim::DESTROY_STAR => ("This whole star system ends now.", Mood::Alarmed),
        rom_sim::CREATE_BODY => ("Here a new world will be born.", Mood::Excited),
        rom_sim::CREATE_STAR => ("Here I will light a new star.", Mood::Excited),
        rom_sim::PLACE_STELLARATOR => ("Here a stellarator will stand.", Mood::Excited),
        _ => ("This world will live.", Mood::Proud),
    };
    Some((at, line, mood))
}

impl PowerStage {
    /// Takes the power orders out of what the brain gave (one of a kind at a time: the brain
    /// asks again while one waits) and asks the director for the shots; returns the rest.
    pub fn push(
        &mut self,
        world: &World,
        me: PlayerId,
        director: &mut Director,
        commands: Vec<Command>,
    ) -> Vec<Command> {
        let mut rest = Vec::new();
        for command in commands {
            if command.player != me || !is_power(&command.kind) {
                rest.push(command);
                continue;
            }
            if self.held.iter().any(|h| h.command.kind == command.kind) {
                continue;
            }
            let Some((pos, line, mood)) = scene(world, me, &command) else {
                rest.push(command);
                continue;
            };
            self.next += 1;
            director.request(Request {
                id: self.next,
                pos,
                line: line.into(),
                mood,
            });
            self.held.push(Held {
                id: self.next,
                command,
                since: Instant::now(),
            });
        }
        rest
    }

    /// The power orders whose shot is ready (or that waited too long), to give now.
    pub fn release(&mut self, director: &Director) -> Vec<Command> {
        let mut out = Vec::new();
        self.held.retain(|h| {
            let due = director.ready(h.id) || h.since.elapsed() >= LONGEST;
            if due {
                out.push(h.command.clone());
            }
            !due
        });
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rom_sim::EntityId;

    fn order(kind: &str, at: Pos) -> Command {
        Command {
            player: crate::selection::PLAYER,
            executor: EntityId(0),
            kind: kind.into(),
            subject: None,
            target_entity: None,
            target_pos: Some(at),
            queue: false,
            text: None,
            facing: None,
        }
    }

    /// A power order is held for the camera and given when its shot is ready; others pass.
    #[test]
    fn a_power_order_waits_for_its_shot() {
        let (_, game) = crate::match_setup::universe_game_for_tests();
        let world = &game.world;
        let me = crate::selection::PLAYER;
        let pos = world.entities().find(|e| e.owner == me).unwrap().pos;
        let mut director = Director::new(me);
        let mut stage = PowerStage::default();
        let rest = stage.push(
            world,
            me,
            &mut director,
            vec![
                order(rom_sim::CREATE_BODY, pos),
                order("move", pos),
                order(rom_sim::CREATE_BODY, pos),
            ],
        );
        let kinds: Vec<&str> = rest.iter().map(|c| c.kind.as_str()).collect();
        assert_eq!(
            kinds,
            ["move"],
            "one power of a kind waits, the rest pass or are dropped"
        );
        assert!(stage.release(&director).is_empty());
        assert!(is_power(rom_sim::DESTROY_CITY) && is_power("bring_life") && !is_power("move"));
    }
}
