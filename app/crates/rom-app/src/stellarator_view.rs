// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Stellarators as the person sees and uses them (task 235): the dial pad a selected
//! stellarator shows (an address typed on the keyboard or with its symbol buttons, then Dial),
//! the player's address book (the addresses it found, or every one with the Stellarator Survey,
//! each redialled with one click), the button that closes the link it dials, the orders behind
//! them, the rings at work drawn on the shown surface, and the lines that tell of links dialed,
//! opened, unanswered and closed.

use rom_render::{ButtonState, HudButton, HudCityName, HudStellarator, IconMark};
use rom_sim::{
    BodyId, Command, EntityId, PlayerId, Pos, Sighting, SimError, StellaratorAddress, World,
};
use std::collections::BTreeMap;

/// The palette slots before the symbols or the address book: close, dial, erase.
pub const FIXED_SLOTS: usize = 3;
/// Symbols or address book entries per page.
pub const PER_PAGE: usize = 12;
/// The address symbols, in order.
pub const SYMBOLS: &[u8; 36] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";
/// Pages of the dial pad's symbols, before the address book's.
pub const PAD_PAGES: usize = SYMBOLS.len() / PER_PAGE;

/// The address typed into the dial pad of the stellarator inspected.
#[derive(Debug, Default)]
pub struct DialPad {
    ring: Option<EntityId>,
    typed: String,
}

impl DialPad {
    /// What is typed for `ring`: empty for another stellarator than the last one typed at.
    pub fn typed(&self, ring: EntityId) -> &str {
        if self.ring == Some(ring) {
            &self.typed
        } else {
            ""
        }
    }

    /// Types symbol `ch` (0-9, A-Z, either case) at `ring`; a fourth starts a new address.
    /// False for any other character.
    pub fn push(&mut self, ring: EntityId, ch: char) -> bool {
        if !ch.is_ascii_alphanumeric() {
            return false;
        }
        let ch = ch.to_ascii_uppercase();
        if self.ring != Some(ring) || self.typed.len() >= 3 {
            self.ring = Some(ring);
            self.typed.clear();
        }
        self.typed.push(ch);
        true
    }

    /// Erases the last symbol typed at `ring`.
    pub fn erase(&mut self, ring: EntityId) {
        if self.ring == Some(ring) {
            self.typed.pop();
        }
    }

    /// The address typed at `ring`, once it has its three symbols.
    pub fn address(&self, ring: EntityId) -> Option<StellaratorAddress> {
        StellaratorAddress::parse(self.typed(ring))
    }

    /// The typed address as shown: missing symbols as underscores.
    pub fn shown(&self, ring: EntityId) -> String {
        let typed = self.typed(ring);
        format!("{typed}{}", "_".repeat(3usize.saturating_sub(typed.len())))
    }
}

/// A stellarator's place: the planet it stands on and the place, by the nearest named city on
/// that planet, or by its face and tile.
pub fn place(world: &World, ring: EntityId) -> String {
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

/// A stellarator's label over its gate: its readable name and its address, "Asellus Australis I
/// · 7T9" (task 255). `None` when `ring` is not a stellarator.
pub fn label(world: &World, ring: EntityId) -> Option<String> {
    let name = world.stellarator_name(ring)?;
    Some(match world.stellarator_address(ring) {
        Some(address) => format!("{name} \u{b7} {address}"),
        None => name,
    })
}

/// A stellarator's name with its address in brackets, for the lines of the event log:
/// "Asellus Australis I (7T9)".
pub fn named(world: &World, ring: EntityId) -> String {
    let Some(name) = world.stellarator_name(ring) else {
        return place(world, ring);
    };
    match world.stellarator_address(ring) {
        Some(address) => format!("{name} ({address})"),
        None => name,
    }
}

/// The names of the stellarators at `address`, joined: the address book entry's second line.
pub fn names_at(world: &World, address: StellaratorAddress) -> String {
    world
        .stellarator_names_at(address)
        .into_iter()
        .map(|(_, name)| name)
        .collect::<Vec<_>>()
        .join(", ")
}

/// The labels over the stellarators on `body` that `me` sees (task 255): in the neutral colour,
/// each where its gate stands, except where fog hides the gate.
pub fn shown_labels(world: &World, me: PlayerId, body: BodyId) -> Vec<HudCityName> {
    if world.stellarators().next().is_none() {
        return Vec::new();
    }
    // The gates in sight, of the player's side, or remembered in the fog.
    let sighted: Vec<EntityId> = world
        .visible_entities(me)
        .into_iter()
        .map(|s| match s {
            Sighting::Live(e) => e.id,
            Sighting::Remembered(b) => b.id,
        })
        .collect();
    world
        .stellarators()
        .filter_map(|(id, _)| {
            let e = world.entity(id)?;
            // The gate is drawn as a neutral thing is: in sight, remembered, or on explored ground.
            let seen = e.pos.body == body
                && (sighted.contains(&id)
                    || world.is_explored_on_body(
                        me,
                        body,
                        e.pos.face,
                        e.pos.x.div_euclid(1000),
                        e.pos.y.div_euclid(1000),
                    ));
            seen.then(|| HudCityName {
                city: id.0,
                owner: 0,
                face: e.pos.face,
                x: e.pos.x,
                y: e.pos.y,
                name: label(world, id).unwrap_or_default(),
                capital: false,
                about: "Stellarator".to_owned(),
            })
        })
        .collect()
}

/// The name of star system `system`; "this world" in a world of one surface.
pub fn system_name(world: &World, system: u32) -> String {
    world
        .systems()
        .iter()
        .find(|s| s.id == system)
        .map_or_else(|| "this world".to_owned(), |s| s.name.clone())
}

/// The order that dials `address` from `from`.
pub fn dial_order(me: PlayerId, from: EntityId, address: StellaratorAddress) -> Command {
    Command {
        text: Some(address.to_string()),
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

/// The button that dials the address typed at `from`, or `address` from the address book
/// (star system `system`).
pub fn dial_button(
    world: &World,
    me: PlayerId,
    from: EntityId,
    address: Option<(StellaratorAddress, Option<u32>)>,
    b: &mut HudButton,
) {
    b.icon = "icons/cmd_rally".into();
    b.effects = vec![
        "Opens a link to a stellarator of that star system, if one answers: units ordered into \
         this stellarator then come out there"
            .to_owned(),
        format!(
            "It stays open for {} at most",
            crate::ascension_view::clock(world, world.stellarator_link_ticks())
        ),
    ];
    if let Some((address, _)) = address {
        b.mark = IconMark::Symbols(address.symbols().map(|c| c as u8));
    }
    match address {
        Some((address, Some(system))) => {
            b.name = format!("Dial {address}");
            let names = names_at(world, address);
            b.price = if names.is_empty() {
                system_name(world, system)
            } else {
                names
            };
        }
        Some((address, None)) => b.name = format!("Dial {address}"),
        None => {
            b.name = "Dial".into();
            b.state = ButtonState::Locked {
                reason: "Type an address of three symbols, 0-9 and A-Z".into(),
            };
            return;
        }
    }
    if let Err(error) = world.dial_check(me, from) {
        b.state = ButtonState::Locked {
            reason: message(&error),
        };
    }
}

/// The button that types symbol `n` (0-9, then A-Z) into the dial pad.
pub fn symbol_button(n: usize, b: &mut HudButton) {
    let symbol = SYMBOLS[n % SYMBOLS.len()];
    b.name = char::from(symbol).to_string();
    // No picture: the symbol itself fills the button.
    b.icon = String::new();
    b.mark = IconMark::Symbols([symbol, 0, 0]);
    let symbol = char::from(symbol);
    b.effects = vec![format!(
        "Types {symbol} into the address (or press {symbol})"
    )];
}

/// The button that erases the last symbol typed.
pub fn erase_button(b: &mut HudButton) {
    b.name = "Erase".into();
    b.icon = "icons/cmd_cancel".into();
    b.effects = vec!["Erases the last symbol of the address (or press Delete)".to_owned()];
}

/// The button that closes the link `from` dials.
pub fn close_button(world: &World, me: PlayerId, from: EntityId, b: &mut HudButton) {
    b.name = "Close the link".into();
    b.icon = "icons/cmd_cancel".into();
    if let Some(link) = world.stellarator_link(from) {
        let left = link.link.closes.saturating_sub(world.tick());
        b.price = match link.peer {
            Some(peer) => format!(
                "To {} · closes in {}",
                place(world, peer),
                crate::ascension_view::clock(world, left)
            ),
            None => format!("Dialing {}", link.link.address),
        };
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
        SimError::NotAStellarator => "Choose a stellarator".into(),
        SimError::NoAddress => "Type an address of three symbols, 0-9 and A-Z".into(),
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

/// A link at the last look: the stellarator that answered (none while dialing), the address
/// dialed, its player, whether it was open and the tick it opens.
type Watched = (Option<EntityId>, StellaratorAddress, PlayerId, bool, u64);

/// The links at the last look, to tell what changed, by the dialing stellarator.
#[derive(Debug, Default)]
pub struct LinkWatch {
    links: BTreeMap<EntityId, Watched>,
    rings: Vec<EntityId>,
    started: bool,
}

impl LinkWatch {
    /// The lines of stellarators placed and of links dialed, opened, unanswered and closed since
    /// the last look, as `me` is told them: every player hears of each, since any player may
    /// use them.
    pub fn lines(&mut self, world: &World, me: PlayerId) -> Vec<String> {
        let tick = world.tick();
        let links: BTreeMap<EntityId, Watched> = world
            .stellarator_links()
            .map(|(from, l)| (from, (l.to, l.address, l.player, l.is_open(tick), l.opens)))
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
                    "Stellarator placed: {}{placed}",
                    named(world, *ring)
                ));
            }
            for (from, (to, address, player, open, _)) in &links {
                match (self.links.get(from), to) {
                    (None, _) => out.push(format!(
                        "{} dialed {address} from {}",
                        who(*player),
                        named(world, *from)
                    )),
                    (Some((_, _, _, false, _)), Some(to)) if *open => out.push(format!(
                        "Stellarator link open: {} to {}",
                        named(world, *from),
                        named(world, *to)
                    )),
                    _ => {}
                }
            }
            for (from, (to, address, player, _, opens)) in &self.links {
                if links.contains_key(from) {
                    continue;
                }
                match to {
                    Some(to) => out.push(format!(
                        "Stellarator link closed: {} to {}",
                        named(world, *from),
                        named(world, *to)
                    )),
                    // Gone at the end of dialing without a stellarator chosen: none answered.
                    None if tick >= *opens => out.push(format!(
                        "No stellarator answered at {address} ({} dialed from {})",
                        who(*player),
                        named(world, *from)
                    )),
                    None => out.push(format!(
                        "The dial of {address} from {} was closed",
                        named(world, *from)
                    )),
                }
            }
        }
        self.links = links;
        self.rings = rings;
        self.started = true;
        out
    }
}
