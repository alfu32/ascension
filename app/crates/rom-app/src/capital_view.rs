// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The capitals the person knows, as the views draw them (task 131): from
//! [`World::known_capitals`], each at the level it is known and nothing finer. A capital known
//! by its system marks the system on the star map; by its planet, the planet in the system view
//! as well; by its city, the city in the world view and on the minimap as well.

use rom_render::{ButtonState, CapitalView, HudButton, HudCapital};
use rom_sim::{
    BodyId, CapitalLevel, Elimination, Entity, EntityId, KnownCapital, PlayerId, SimError, World,
};

/// How far outside the city's economic radius the ring round a capital lies, in milli-tiles.
const RING_MARGIN: i64 = 1_500;

/// The capitals known at city level that stand on `body`, for the world view and the minimap;
/// `radius` gives a city's economic radius in milli-tiles (0 when unknown), which the ring
/// round it clears. A capital out of sight is remembered at its last known place.
pub fn surface_capitals(
    known: &[KnownCapital],
    body: BodyId,
    radius: impl Fn(EntityId) -> i64,
    fallback_radius: i64,
) -> Vec<HudCapital> {
    known
        .iter()
        .filter(|k| k.level == CapitalLevel::City)
        .filter_map(|k| {
            let (city, pos) = (k.city?, k.pos?);
            (pos.body == body).then(|| {
                let economic = radius(city);
                let economic = if economic > 0 {
                    economic
                } else {
                    fallback_radius
                };
                HudCapital {
                    city: city.0,
                    owner: owner_byte(k.owner),
                    face: pos.face,
                    x: pos.x,
                    y: pos.y,
                    ring: economic + RING_MARGIN,
                    remembered: !k.visible,
                }
            })
        })
        .collect()
}

/// Every known capital's system, and its planet from the planet level on, for the system view
/// and the star map.
pub fn space_capitals(known: &[KnownCapital]) -> Vec<CapitalView> {
    known
        .iter()
        .filter_map(|k| {
            Some(CapitalView {
                owner: owner_byte(k.owner),
                system: k.system?,
                body: k.body.map(|b| b.0),
            })
        })
        .collect()
}

/// [`surface_capitals`] of what `me` knows on `body`, ringed outside each city's radius.
pub fn shown_capitals(world: &World, me: PlayerId, body: BodyId) -> Vec<HudCapital> {
    let rules = world.rules();
    // A city no longer in the world keeps the widest base radius of a city type.
    let fallback = rules
        .entity_types
        .values()
        .filter_map(|et| et.territory.as_ref())
        .filter(|t| t.is_city)
        .map(|t| t.economic_radius)
        .max()
        .unwrap_or(0);
    surface_capitals(
        &world.known_capitals(me),
        body,
        |id| world.city_economic_radius(id),
        fallback,
    )
}

/// Whether `me` knows the city `id` as a capital: its own, an ally's, or an enemy's known at
/// city level.
pub fn is_known_capital(known: &[KnownCapital], id: EntityId) -> bool {
    known.iter().any(|k| k.city == Some(id))
}

/// What the help line says of a selected capital (task 131): what losing it does under the
/// match's elimination rule (task 221). `None` for any other entity.
pub fn capital_help(world: &World, me: PlayerId, entity: &Entity) -> Option<String> {
    if !is_known_capital(&world.known_capitals(me), entity.id) {
        return None;
    }
    let sudden = match world.match_options().elimination {
        Elimination::Conquest => {
            // The capital passes on: its loss costs income and research for a while.
            let minutes = loss_minutes(world);
            return Some(if entity.owner == me {
                format!(
                    "Your capital: if lost, your largest city takes over; income, research slow {minutes} min"
                )
            } else if world.enemies(me, entity.owner) {
                format!(
                    "Enemy capital: taking it slows its owner's income and research for {minutes} min"
                )
            } else {
                "Allied capital: if it falls, its owner's largest city becomes the capital".into()
            });
        }
        Elimination::Capital => false,
        Elimination::SuddenDeath => true,
    };
    let lose = if sudden {
        "if an enemy takes it"
    } else {
        "if an enemy holds it long enough"
    };
    Some(if entity.owner == me {
        format!("Your capital: {lose}, you lose the game")
    } else if world.enemies(me, entity.owner) {
        let how = if sudden {
            "taking it"
        } else {
            "holding it long enough"
        };
        format!("Enemy capital: {how} defeats its owner")
    } else {
        format!("Allied capital: {lose}, its owner loses the game")
    })
}

/// Game minutes the penalty for losing a capital lasts: the longest duration of the rows of the
/// definitions tagged `capital_loss`.
fn loss_minutes(world: &World) -> u64 {
    let rules = world.rules();
    let ticks = rules
        .tags
        .values()
        .find(|t| t.key == rom_sim::CAPITAL_LOSS_TAG)
        .map_or(0, |tag| {
            rules
                .tags_by_def
                .iter()
                .filter(|(_, tags)| tags.contains(&tag.id))
                .flat_map(|(def, _)| rules.modifiers_from(*def))
                .filter_map(|m| m.duration_ticks)
                .max()
                .unwrap_or(0)
        });
    minutes(world, ticks.max(0) as u64)
}

/// Whole game minutes in `ticks`, rounded up.
fn minutes(world: &World, ticks: u64) -> u64 {
    ticks.div_ceil(ticks_per_minute(world))
}

fn ticks_per_minute(world: &World) -> u64 {
    world
        .rules()
        .constant("sim.ticks_per_second")
        .unwrap_or(20)
        .max(1) as u64
        * 60
}

/// The city of `me` a "Make capital" button is offered for (task 221): the one selected, an own
/// complete city (not an automated colony) that is not the capital.
pub fn move_candidate(world: &World, me: PlayerId, selected: &[&Entity]) -> Option<EntityId> {
    let [city] = selected else {
        return None;
    };
    (city.owner == me
        && city.build_progress.is_none()
        && world.counts_as_city(city.type_id)
        && world.capital(me) != Some(city.id))
    .then_some(city.id)
}

/// The "Make capital" button of `city` (task 221): its price, what it does and whether it can be
/// pressed now, as the palette shows it.
pub fn move_button(world: &World, me: PlayerId, city: EntityId, button: &mut HudButton) {
    let rules = world.rules();
    let wait = minutes(world, world.capital_move_ticks());
    let cooldown = minutes(world, world.capital_move_cooldown_ticks());
    button.name = format!("Make capital ({wait} min)");
    button.icon = "icons/capital".into();
    let price = world.capital_move_price(me);
    button.price = price
        .iter()
        .map(|(resource, amount)| format!("{amount} {}", rules.def(*resource).name))
        .collect::<Vec<_>>()
        .join(", ");
    button.effects = vec![
        format!("Becomes your capital {wait} min after the order; the capital stays until then"),
        format!("The next move waits {cooldown} min after this one"),
    ];
    button.state = match world.check_capital_move(me, city) {
        Ok(()) => ButtonState::Ready,
        Err(SimError::InsufficientResources) => {
            let purse = world
                .players()
                .find(|p| p.id == me)
                .map(|p| p.resources.clone())
                .unwrap_or_default();
            ButtonState::Unaffordable {
                missing: price
                    .iter()
                    .filter_map(|(resource, amount)| {
                        let short = amount - purse.get(resource).copied().unwrap_or(0);
                        (short > 0).then(|| (crate::hud::resource_icon(rules, *resource), short))
                    })
                    .collect(),
            }
        }
        Err(SimError::CapitalMoving) => {
            let going = world.capital_move(me);
            let left = going.map_or(0, |m| m.ends.saturating_sub(world.tick()));
            let to = going
                .and_then(|m| world.city_name(m.city))
                .unwrap_or("another city");
            ButtonState::Locked {
                reason: format!(
                    "The capital is moving to {to}: {} left",
                    crate::ascension_view::clock(world, left)
                ),
            }
        }
        Err(SimError::CapitalMoveCooling) => {
            let left = world.capital_move_ready(me).saturating_sub(world.tick());
            ButtonState::Locked {
                reason: format!(
                    "The capital moved lately: next move in {}",
                    crate::ascension_view::clock(world, left)
                ),
            }
        }
        Err(error) => ButtonState::Locked {
            reason: error.to_string(),
        },
    };
}

/// The order that moves `me`'s capital to `city`.
pub fn move_order(me: PlayerId, city: EntityId) -> rom_sim::Command {
    rom_sim::Command {
        player: me,
        executor: city,
        kind: rom_sim::MOVE_CAPITAL.into(),
        subject: None,
        target_entity: None,
        target_pos: None,
        queue: false,
        text: None,
        facing: None,
    }
}

/// The lines at the top of the screen for `me` (task 221), as the ascension countdowns are
/// shown: a capital move under way, and the penalty for a lost capital while it lasts, each
/// with its time left.
pub fn banner(world: &World, me: PlayerId) -> Vec<(String, [u8; 4])> {
    let mut lines = Vec::new();
    if let Some(going) = world.capital_move(me) {
        let to = world.city_name(going.city).unwrap_or("a city");
        lines.push((
            format!(
                "CAPITAL MOVING TO {}  {}",
                to.to_uppercase(),
                crate::ascension_view::clock(world, going.ends.saturating_sub(world.tick()))
            ),
            GOLD,
        ));
    }
    for (def, end) in world.timed_effects(me) {
        let rules = world.rules();
        let what = timed_effect_words(rules, def);
        lines.push((
            format!(
                "{}: {what}  {}",
                rules.def(def).name.to_uppercase(),
                crate::ascension_view::clock(world, end.saturating_sub(world.tick()))
            ),
            AMBER,
        ));
    }
    lines
}

/// What a timed effect does, short: "-20 % income, +25 % research time".
fn timed_effect_words(rules: &rom_rules::Rules, def: rom_rules::DefId) -> String {
    let mut income = None;
    let mut parts = Vec::new();
    for m in rules.modifiers_from(def) {
        if m.op != rom_rules::ModifierOp::Pct {
            continue;
        }
        if m.stat_key.starts_with("income.") {
            income.get_or_insert(m.value);
        } else {
            parts.push(format!(
                "{}{} % {}",
                if m.value > 0 { "+" } else { "-" },
                m.value.unsigned_abs(),
                m.stat_key.replace('_', " ")
            ));
        }
    }
    if let Some(value) = income {
        parts.insert(
            0,
            format!(
                "{}{} % income",
                if value > 0 { "+" } else { "-" },
                value.unsigned_abs()
            ),
        );
    }
    parts.join(", ")
}

/// The banner's colours: a move in gold, a penalty in amber.
const GOLD: [u8; 4] = [232, 196, 96, 255];
const AMBER: [u8; 4] = [236, 150, 64, 255];

/// Remembers `me`'s capital and words its changes for the event line (task 221): "Ostia is
/// your new capital", after "Roma has fallen" when the old one was lost.
#[derive(Debug, Default)]
pub struct CapitalNotices {
    last: Option<EntityId>,
    started: bool,
}

impl CapitalNotices {
    /// The line for the change since the last call, if the capital changed; the first call
    /// only remembers.
    pub fn update(&mut self, world: &World, me: PlayerId) -> Option<(String, EntityId)> {
        let now = world.capital(me);
        let (last, started) = (self.last, self.started);
        self.last = now;
        self.started = true;
        if !started || now == last {
            return None;
        }
        let city = now?;
        let name = world.city_name(city).unwrap_or("A city").to_owned();
        let fell = last.and_then(|old| {
            let gone = world.entity(old).is_none_or(|e| e.owner != me);
            gone.then(|| world.city_name(old).unwrap_or("your capital").to_owned())
        });
        Some((
            match fell {
                Some(old) => format!("{old} has fallen: {name} is your new capital"),
                None => format!("{name} is your new capital"),
            },
            city,
        ))
    }
}

fn owner_byte(owner: PlayerId) -> u8 {
    u8::try_from(owner.0).unwrap_or(u8::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rom_sim::Pos;

    const HOME: BodyId = BodyId(3);

    /// A capital of `owner` known at `level`: fields finer than the level stay empty, as
    /// [`World::known_capitals`] gives them.
    fn known(owner: u32, level: CapitalLevel, visible: bool) -> KnownCapital {
        let planet = level >= CapitalLevel::Planet;
        let city = level == CapitalLevel::City;
        KnownCapital {
            owner: PlayerId(owner),
            level,
            system: Some(7),
            body: planet.then_some(HOME),
            city: city.then_some(EntityId(40 + owner)),
            pos: city.then_some(Pos {
                x: 12_500,
                y: 30_000,
                face: 2,
                body: HOME,
            }),
            visible,
        }
    }

    fn marks(k: &[KnownCapital]) -> (Vec<HudCapital>, Vec<CapitalView>) {
        (
            surface_capitals(k, HOME, |_| 16_000, 16_000),
            space_capitals(k),
        )
    }

    #[test]
    fn a_capital_known_by_its_system_marks_only_the_system() {
        let (surface, space) = marks(&[known(2, CapitalLevel::System, false)]);
        assert!(surface.is_empty(), "no city, no minimap");
        assert_eq!(
            space,
            vec![CapitalView {
                owner: 2,
                system: 7,
                body: None
            }],
            "no planet"
        );
    }

    #[test]
    fn a_capital_known_by_its_planet_marks_the_system_and_the_planet() {
        let (surface, space) = marks(&[known(2, CapitalLevel::Planet, false)]);
        assert!(surface.is_empty(), "no city, no minimap");
        assert_eq!(
            space,
            vec![CapitalView {
                owner: 2,
                system: 7,
                body: Some(HOME.0)
            }]
        );
    }

    #[test]
    fn a_capital_known_by_its_city_marks_all_three_and_a_remembered_one_is_faded() {
        let (surface, space) = marks(&[
            known(1, CapitalLevel::City, true),
            known(2, CapitalLevel::City, false),
        ]);
        assert_eq!(space.len(), 2);
        assert!(space.iter().all(|c| c.body == Some(HOME.0)));
        assert_eq!(surface.len(), 2);
        let own = surface[0];
        assert_eq!((own.city, own.owner, own.face), (41, 1, 2));
        assert_eq!((own.x, own.y), (12_500, 30_000));
        assert!(!own.remembered, "in sight");
        assert!(surface[1].remembered, "out of sight: remembered");
        // The ring clears the city's economic radius.
        assert!(own.ring > 16_000);
    }

    #[test]
    fn a_capital_on_another_planet_is_not_drawn_on_this_one() {
        let k = [known(2, CapitalLevel::City, true)];
        assert!(surface_capitals(&k, BodyId(9), |_| 16_000, 16_000).is_empty());
        assert_eq!(
            space_capitals(&k).len(),
            1,
            "its system and planet still show"
        );
    }

    #[test]
    fn a_vanished_city_keeps_a_ring_of_the_fallback_radius() {
        let k = [known(2, CapitalLevel::City, false)];
        let surface = surface_capitals(&k, HOME, |_| 0, 16_000);
        assert_eq!(surface[0].ring, 16_000 + RING_MARGIN);
    }
}
