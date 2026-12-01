// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The autopilot drives the HUD like a person (task 198): for a construction, a training or a
//! research the brain decided on, it selects the entity, opens the palette's tab and page, shows
//! the button armed and gives the order through the button's own action (`PickEvent::HudClick`,
//! the code a click runs); a construction then shows its placement ghost for a moment and is
//! placed with a click at the chosen site. One sequence at a time, with human pauses; orders that
//! come while one plays, orders of other kinds, and any sequence that cannot be completed (a button not found or a step stuck),
//! are given as the brain made them, so the economy never waits on the picture. It only makes the
//! events the window's own pointer would make; nothing here touches the simulation.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use rom_render::{
    HudPalette, HudRegionKind, Modifiers, PaletteTab, PickEvent, PointerButton, SurfacePos,
};
use rom_rules::{DefKind, EntityClass};
use rom_sim::{Command, PlayerId, World};

/// Pause after each step of a sequence.
const AFTER_SELECT: Duration = Duration::from_millis(900);
const AFTER_TAB: Duration = Duration::from_millis(700);
const AFTER_PAGE: Duration = Duration::from_millis(600);
const AFTER_PRESS: Duration = Duration::from_millis(900);
/// The most a sequence may take before the brain's own order is given instead.
const STUCK: Duration = Duration::from_secs(12);

#[derive(Debug)]
enum Step {
    Tab,
    Find,
    Press,
    Place,
    Done,
}

#[derive(Debug)]
struct Sequence {
    command: Command,
    tab: PaletteTab,
    step: Step,
    due: Instant,
    started: Instant,
    pages_seen: usize,
}

/// What a loop turn of the driver asks for.
#[derive(Debug, Default)]
pub struct Turn {
    /// Pick events to hand to the controller, in order.
    pub picks: Vec<PickEvent>,
    /// Orders to give as the brain made them.
    pub direct: Vec<Command>,
    /// The order whose sequence begins now (its narration line goes with the selection).
    pub begins: Option<Command>,
}

/// Plays the brain's orders through the HUD.
#[derive(Debug, Default)]
pub struct HudDriver {
    queue: VecDeque<Command>,
    current: Option<Sequence>,
}

fn surface_of(pos: rom_sim::Pos) -> SurfacePos {
    SurfacePos {
        face: pos.face,
        x: i64::from(pos.x),
        y: i64::from(pos.y),
    }
}

fn click(world: &World, id: rom_sim::EntityId) -> Option<PickEvent> {
    let pos = world.entity(id)?.pos;
    Some(PickEvent::Click {
        world_point: (pos.x as f32 / 1000.0, pos.y as f32 / 1000.0),
        surface: surface_of(pos),
        entity: Some(id.0),
        modifiers: Modifiers::default(),
        double: false,
        on_screen: Vec::new(),
        place: false,
    })
}

fn hud(region: HudRegionKind, index: usize) -> PickEvent {
    PickEvent::HudClick {
        region,
        index,
        button: PointerButton::Left,
        modifiers: Modifiers::default(),
    }
}

impl HudDriver {
    /// Takes the orders the brain gave: those that have a button wait for their turn, the rest
    /// are returned to be given at once.
    pub fn push(&mut self, world: &World, me: PlayerId, commands: Vec<Command>) -> Vec<Command> {
        let mut direct = Vec::new();
        for command in commands {
            // One sequence is played at a time, at the pace a viewer can follow. An order that
            // comes while one is under way is given at once: the game runs faster than a
            // person's hands, and the economy must not wait on the picture.
            let free = self.current.is_none() && self.queue.is_empty();
            if free && command.player == me && Self::tab_of(world, &command).is_some() {
                self.queue.push_back(command);
            } else {
                direct.push(command);
            }
        }
        direct
    }

    /// The tab whose button gives this order: Build for a construction, Train for a unit a
    /// building trains, Research for a technology.
    fn tab_of(world: &World, command: &Command) -> Option<PaletteTab> {
        let subject = command.subject?;
        let rules = world.rules();
        match rules.def(subject).kind {
            DefKind::Tech => Some(PaletteTab::Research),
            DefKind::EntityType => {
                let class = rules.entity_types.get(&subject)?.class;
                let executor = world.entity(command.executor)?;
                let executor_class = rules.entity_types.get(&executor.type_id)?.class;
                match (class, executor_class) {
                    (EntityClass::Building, EntityClass::Unit) => Some(PaletteTab::Build),
                    (EntityClass::Unit, EntityClass::Building) => Some(PaletteTab::Train),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// One look: does the next step of the sequence when its pause is over. `palette` is the
    /// controller's palette as it stands now.
    pub fn turn(&mut self, world: &World, me: PlayerId, palette: Option<&HudPalette>) -> Turn {
        let now = Instant::now();
        let mut turn = Turn::default();
        if self.current.is_none() {
            // The next order, if its executor is still there.
            while let Some(command) = self.queue.pop_front() {
                let Some(tab) = Self::tab_of(world, &command) else {
                    turn.direct.push(command);
                    continue;
                };
                let Some(select) = click(world, command.executor) else {
                    turn.direct.push(command);
                    continue;
                };
                turn.picks.push(select);
                turn.begins = Some(command.clone());
                self.current = Some(Sequence {
                    command,
                    tab,
                    step: Step::Tab,
                    due: now + AFTER_SELECT,
                    started: now,
                    pages_seen: 0,
                });
                break;
            }
            return turn;
        }
        let Some(seq) = self.current.as_mut() else {
            return turn;
        };
        if now.duration_since(seq.started) > STUCK {
            // Stuck: give the brain's order itself, and go on.
            let command = seq.command.clone();
            self.current = None;
            turn.picks.push(PickEvent::Escape);
            turn.direct.push(command);
            return turn;
        }
        if now < seq.due {
            return turn;
        }
        let rules = world.rules();
        let faction = world.players().find(|p| p.id == me).map(|p| p.faction);
        match seq.step {
            Step::Tab => {
                turn.picks
                    .push(hud(HudRegionKind::PaletteTab, seq.tab.index()));
                seq.step = Step::Find;
                seq.due = now + AFTER_TAB;
            }
            Step::Find => {
                let wanted = seq
                    .command
                    .subject
                    .zip(faction)
                    .map(|(s, f)| rules.display_name(s, f).to_owned());
                let slot = palette
                    .filter(|p| p.tab == seq.tab)
                    .and_then(|p| p.buttons.iter().find(|b| Some(&b.name) == wanted.as_ref()))
                    .map(|b| b.slot);
                match (slot, palette) {
                    (Some(_), _) => seq.step = Step::Press,
                    (None, Some(p))
                        if p.tab == seq.tab && p.pages > 1 && seq.pages_seen + 1 < p.pages =>
                    {
                        // The button is on another page of the palette: turn to the next.
                        turn.picks.push(hud(HudRegionKind::PaletteArrow, 1));
                        seq.pages_seen += 1;
                        seq.due = now + AFTER_PAGE;
                    }
                    (None, Some(p)) if p.tab != seq.tab => {
                        turn.picks
                            .push(hud(HudRegionKind::PaletteTab, seq.tab.index()));
                        seq.due = now + AFTER_PAGE;
                    }
                    _ => {
                        // No such button: the brain's order is given as it was.
                        let command = seq.command.clone();
                        self.current = None;
                        turn.direct.push(command);
                    }
                }
            }
            Step::Press => {
                let wanted = seq
                    .command
                    .subject
                    .zip(faction)
                    .map(|(s, f)| rules.display_name(s, f).to_owned());
                if let Some(slot) = palette
                    .and_then(|p| p.buttons.iter().find(|b| Some(&b.name) == wanted.as_ref()))
                    .map(|b| b.slot)
                {
                    turn.picks.push(hud(HudRegionKind::CommandSlot, slot));
                }
                // A construction arms the placement ghost; a training or research is given.
                seq.step = if seq.tab == PaletteTab::Build {
                    Step::Place
                } else {
                    Step::Done
                };
                seq.due = now + AFTER_PRESS;
            }
            Step::Place => {
                match seq.command.target_pos {
                    Some(at) => turn.picks.push(PickEvent::Click {
                        world_point: (at.x as f32 / 1000.0, at.y as f32 / 1000.0),
                        surface: surface_of(at),
                        entity: None,
                        modifiers: Modifiers::default(),
                        double: false,
                        on_screen: Vec::new(),
                        place: false,
                    }),
                    None => {
                        let command = seq.command.clone();
                        turn.picks.push(PickEvent::Escape);
                        turn.direct.push(command);
                    }
                }
                seq.step = Step::Done;
                seq.due = now + AFTER_PAGE;
            }
            Step::Done => {
                self.current = None;
            }
        }
        turn
    }
}
