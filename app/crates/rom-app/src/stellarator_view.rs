// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Stellarators as the person sees and uses them (task 235): the address book a selected
//! stellarator shows (every other one, by planet and place, to dial), the button that closes
//! the link it dials, the orders behind them, the rings at work drawn on the shown surface, and
//! the lines that tell of links opened and closed.

use rom_render::{ButtonState, HudButton, HudStellarator};
use rom_sim::{BodyId, Command, EntityId, PlayerId, Pos, SimError, World};
use std::collections::BTreeMap;

/// The address book's entries per page (the first slot closes the link).
pub const PER_PAGE: usize = 14;

/// A stellarator's address: the planet it stands on and the place, by the nearest named city
/// on that planet, or by its face and tile.
pub fn address(world: &World, ring: EntityId) -> String {
    let Some(pos) = world.entity(ring).map(|e| e.pos) else {
        return "gone".to_owned();
    };
    let planet = world
        .body(pos.body)
        .map_or_else(|| "this planet".to_owned(), |b| b.name.clone());
    let near = world
        .city_names()
        .filter_map(|(city, name)| {
            let at = world.entity(city)?.pos;
            (at.body == pos.body).then(|| (world.distance(at, pos).unwrap_or(u64::MAX), name))
        })
        .min_by_key(|(d, _)| *d)
        .map(|(_, name)| name.to_owned());
    match near {
        Some(city) => format!("{planet}, near {city}"),
        None => format!(
            "{planet}, face {} at {}, {}",
            pos.face + 1,
            pos.x / 1000,
            pos.y / 1000
        ),
    }
}

/// The other stellarators, in id order: the address book of `ring`.
pub fn others(world: &World, ring: EntityId) -> Vec<EntityId> {
    world
        .stellarators()
        .map(|(id, _)| id)
        .filter(|id| *id != ring)
        .collect()
}

/// The order that dials from `from` to `to`.
pub fn dial_order(me: PlayerId, from: EntityId, to: EntityId) -> Command {
    Command {
        target_entity: Some(to),
        ..order(me, from, rom_sim::DIAL_STELLARATOR)
    }
}

/// The order that closes the link `from` dials.
pub fn close_order(me: PlayerId, from: EntityId) -> Command {
    order(me, from, rom_sim::CLOSE_STELLARATOR)
}

/// The order that places a stellarator centred at `at`, turned to `facing`.
pub fn place_order(me: PlayerId, at: Pos, facing: u16) -> Command {
    Command {
        target_pos: Some(at),
        facing: Some(facing),
        ..order(me, EntityId(0), rom_sim::PLACE_STELLARATOR)
    }
}

fn order(me: PlayerId, executor: EntityId, kind: &str) -> Command {
    Command {
        player: me,
        executor,
        kind: kind.into(),
        subject: None,
        target_entity: None,
        target_pos: None,
        queue: false,
        text: None,
        facing: None,
    }
}

/// The button that dials from `from` to `to`.
pub fn dial_button(world: &World, me: PlayerId, from: EntityId, to: EntityId, b: &mut HudButton) {
    b.name = format!("Dial {}", address(world, to));
    b.icon = "icons/cmd_rally".into();
    b.effects = vec![
        "Opens a link: units ordered into this stellarator come out at that one".to_owned(),
        format!(
            "It stays open for {} at most",
            crate::ascension_view::clock(world, world.stellarator_link_ticks())
        ),
    ];
    if let Err(error) = world.dial_check(me, from, to) {
        b.state = ButtonState::Locked {
            reason: message(&error),
        };
    }
}

/// The button that closes the link `from` dials.
pub fn close_button(world: &World, me: PlayerId, from: EntityId, b: &mut HudButton) {
    b.name = "Close the link".into();
    b.icon = "icons/cmd_cancel".into();
    if let Some(link) = world.stellarator_link(from) {
        let left = link.link.closes.saturating_sub(world.tick());
        b.price = format!(
            "To {} · closes in {}",
            address(world, link.peer),
            crate::ascension_view::clock(world, left)
        );
    }
    if let Err(error) = world.close_check(me, from) {
        b.state = ButtonState::Locked {
            reason: message(&error),
        };
    }
}

/// Why a stellarator order is refused, in the person's words.
pub fn message(error: &SimError) -> String {
    match error {
        SimError::NoStellaratorSite => {
            "Choose open land of a habitable planet, or of a body brought to life".into()
        }
        SimError::NotAStellarator => "Choose another stellarator".into(),
        SimError::StellaratorBusy => {
            "That stellarator is linked already: wait until its link closes".into()
        }
        SimError::NotYourLink => "Only the player who dialed closes this link".into(),
        SimError::NoLink => "No link is open here".into(),
        SimError::CannotGoThrough => {
            "Spacecraft and units aboard do not go through a stellarator".into()
        }
        SimError::StellaratorReceiving => {
            "This stellarator receives: travellers only come out of it".into()
        }
        other => {
            let text = other.to_string();
            let mut chars = text.chars();
            chars.next().map_or_else(String::new, |c| {
                c.to_uppercase().collect::<String>() + chars.as_str()
            })
        }
    }
}

/// The stellarators at work on `body`: dialing, receiving or holding a link open.
pub fn hud_stellarators(world: &World, body: BodyId) -> Vec<HudStellarator> {
    let Some(type_id) = world.stellarator_type() else {
        return Vec::new();
    };
    let Some(opening) = world.rules().entity_types[&type_id].stellarator else {
        return Vec::new();
    };
    let tick = world.tick();
    world
        .stellarators()
        .filter_map(|(id, _)| {
            let entity = world.entity(id)?;
            if entity.pos.body != body {
                return None;
            }
            let ring = world.stellarator_link(id)?;
            let link = ring.link;
            let dial = if link.is_open(tick) {
                1000
            } else {
                let span = link.opens.saturating_sub(link.dialed).max(1);
                (tick.saturating_sub(link.dialed) * 1000 / span).min(999) as u16
            };
            Some(HudStellarator {
                id: id.0,
                dial,
                receiving: !ring.dialing,
                open_ticks: u32::try_from(tick.saturating_sub(link.opens)).unwrap_or(u32::MAX),
                left_ticks: u32::try_from(link.closes.saturating_sub(tick)).unwrap_or(u32::MAX),
                opening_radius: i32::try_from(opening.opening_radius).unwrap_or(0),
                opening_height: i32::try_from(opening.opening_height).unwrap_or(0),
            })
        })
        .collect()
}

/// The links at the last look, to tell what changed: dialing ring → (receiving ring, player,
/// open).
#[derive(Debug, Default)]
pub struct LinkWatch {
    links: BTreeMap<EntityId, (EntityId, PlayerId, bool)>,
    rings: Vec<EntityId>,
    started: bool,
}

impl LinkWatch {
    /// The lines of stellarators placed and of links dialed, opened and closed since the last
    /// look, as `me` is told them: every player hears of each, since any player may use them.
    pub fn lines(&mut self, world: &World, me: PlayerId) -> Vec<String> {
        let tick = world.tick();
        let links: BTreeMap<EntityId, (EntityId, PlayerId, bool)> = world
            .stellarator_links()
            .map(|(from, l)| (from, (l.to, l.player, l.is_open(tick))))
            .collect();
        let rings: Vec<EntityId> = world.stellarators().map(|(id, _)| id).collect();
        let mut out = Vec::new();
        if self.started {
            let who = |player: PlayerId| {
                if player == me {
                    "You".to_owned()
                } else {
                    crate::ascension_view::player_name(world, me, player)
                }
            };
            for ring in rings.iter().filter(|r| !self.rings.contains(r)) {
                let by = world
                    .stellarators()
                    .find(|(id, _)| id == ring)
                    .map(|(_, p)| p.by);
                let placed = by.map_or_else(String::new, |by| format!(" by {}", who(by)));
                out.push(format!(
                    "A stellarator was placed{placed} at {}",
                    address(world, *ring)
                ));
            }
            for (from, (to, player, open)) in &links {
                match self.links.get(from) {
                    None => out.push(format!(
                        "{} dialed from {} to {}",
                        who(*player),
                        address(world, *from),
                        address(world, *to)
                    )),
                    Some((_, _, false)) if *open => out.push(format!(
                        "A stellarator link is open from {} to {}",
                        address(world, *from),
                        address(world, *to)
                    )),
                    _ => {}
                }
            }
            for (from, (to, _, _)) in &self.links {
                if !links.contains_key(from) {
                    out.push(format!(
                        "The stellarator link from {} to {} has closed",
                        address(world, *from),
                        address(world, *to)
                    ));
                }
            }
        }
        self.links = links;
        self.rings = rings;
        self.started = true;
        out
    }
}
