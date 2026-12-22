// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Jump inhibitor fields for the person (task 257): the tier and radius of each field in words,
//! the rings the system view draws, the notice that opens the first time the person's ships fly
//! out of, into or through an enemy field, and the event lines each time the rule applies.
//!
//! A field has one of three tiers, read from its radius: planetary (as built), wider orbit
//! (widened by research) and solar (over the whole system, its boundary the system's edge).

use std::collections::BTreeSet;

use rom_render::{FieldView, HudNoticeDialog};
use rom_sim::{EntityId, InhibitorField, PlayerId, Pos, Topology, World};

use crate::journey_view::Trip;
use crate::space_view::Notice;

/// The notice's buttons, left to right.
pub const SHOW_BUTTON: usize = 0;
/// "Select ships to attack it"; the third, "OK", only closes it.
pub const SELECT_BUTTON: usize = 1;

/// The tier of a field, by how far it reaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    /// As built: the planet and its orbit.
    Planetary,
    /// Widened by research beyond the planet's orbit.
    WiderOrbit,
    /// Over the whole system: its boundary is the system's edge.
    Solar,
}

impl Tier {
    /// The tier's name as players read it.
    pub fn name(self) -> &'static str {
        match self {
            Tier::Planetary => "planetary",
            Tier::WiderOrbit => "wider orbit",
            Tier::Solar => "solar",
        }
    }
}

/// The width of the plane of `system`, milli-tiles.
fn plane_width(world: &World, system: u32) -> Option<i64> {
    let space = world.space_of(system)?;
    match world.surface(space)?.topology() {
        Topology::Flat { width, .. } => Some(i64::from(width) * 1000),
        Topology::Cube(_) => None,
    }
}

/// The tier of `field`: solar when it covers its system's plane, planetary at its type's base
/// radius, wider orbit when research has widened it.
pub fn tier(world: &World, field: &InhibitorField) -> Tier {
    if plane_width(world, field.system).is_some_and(|w| field.covers_plane(w)) {
        return Tier::Solar;
    }
    let base = world
        .entity(field.inhibitor)
        .and_then(|e| world.rules().entity_types[&e.type_id].inhibitor.as_ref())
        .map_or(field.radius, |i| i.field_radius);
    if field.radius > base {
        Tier::WiderOrbit
    } else {
        Tier::Planetary
    }
}

/// Whole tiles of a radius in milli-tiles, rounded.
fn tiles(radius: i64) -> i64 {
    (radius + 500) / 1000
}

fn body_name(world: &World, field: &InhibitorField) -> String {
    world
        .body(field.planet)
        .map_or_else(|| "its planet".to_owned(), |b| b.name.clone())
}

fn system_name(world: &World, system: u32) -> String {
    world
        .systems()
        .iter()
        .find(|s| s.id == system)
        .map_or_else(|| format!("system {system}"), |s| s.name.clone())
}

/// The field as a phrase: "a 12-tile field around Sol III (wider orbit)", or "the whole Sol
/// system (solar field)".
pub fn field_phrase(world: &World, field: &InhibitorField) -> String {
    match tier(world, field) {
        Tier::Solar => format!(
            "the whole {} system (solar field)",
            system_name(world, field.system)
        ),
        tier => {
            let n = tiles(field.radius);
            format!(
                "{} {n}-tile field around {} ({})",
                article(n),
                body_name(world, field),
                tier.name()
            )
        }
    }
}

/// "a" or "an" before a number said aloud: an 8, an 11, an 18, an 80.
fn article(n: i64) -> &'static str {
    let digits = n.to_string();
    let said_with_vowel = digits.starts_with('8')
        || (matches!(digits.len() % 3, 2)
            && (digits.starts_with("11") || digits.starts_with("18")));
    if said_with_vowel { "an" } else { "a" }
}

/// The words on the field's ring: "Jump inhibitor field (Romans): wider orbit, 12 tiles".
pub fn field_label(world: &World, field: &InhibitorField) -> String {
    let owner = world.players().find(|p| p.id == field.owner).map_or_else(
        || format!("player {}", field.owner.0),
        |p| world.rules().def(p.faction).name.clone(),
    );
    match tier(world, field) {
        Tier::Solar => format!("Jump inhibitor field ({owner}): solar, the whole system"),
        tier => format!(
            "Jump inhibitor field ({owner}): {}, {} tiles",
            tier.name(),
            tiles(field.radius)
        ),
    }
}

/// Whether `me` knows of the inhibitor of `field`: its own or an ally's, or one standing on
/// ground `me` has explored (the rule the computer players use).
fn knows(world: &World, me: PlayerId, field: &InhibitorField) -> bool {
    let team = |id: PlayerId| world.players().find(|p| p.id == id).map(|p| p.team);
    field.owner == me
        || (team(me).is_some() && team(me) == team(field.owner))
        || world.entity(field.inhibitor).is_some_and(|e| {
            world.is_explored_on_body(
                me,
                e.pos.body,
                e.pos.face,
                e.pos.x.div_euclid(1000),
                e.pos.y.div_euclid(1000),
            )
        })
}

/// The fields `me` knows of in every system, for the system view's rings, by system then
/// inhibitor.
pub fn field_views(world: &World, me: PlayerId) -> Vec<FieldView> {
    let Some(reach) = world
        .rules()
        .constant("space.orbit_reach")
        .filter(|r| *r > 0)
    else {
        return Vec::new();
    };
    let mut systems: Vec<u32> = world
        .jump_inhibitors()
        .filter_map(|(e, _)| world.body(e.pos.body).map(|b| b.system))
        .collect();
    systems.sort_unstable();
    systems.dedup();
    systems
        .into_iter()
        .flat_map(|system| world.inhibitor_fields(system))
        .filter(|f| knows(world, me, f))
        .map(|f| FieldView {
            system: f.system,
            planet: f.planet.0,
            owner: u8::try_from(f.owner.0).unwrap_or(u8::MAX),
            enemy: world.enemies(me, f.owner),
            reaches: f.radius as f32 / reach as f32,
            solar: tier(world, &f) == Tier::Solar,
            label: field_label(world, &f),
        })
        .collect()
}

/// The field of the jump inhibitor the person knows of in `system` that holds its ships, the
/// widest first: what the star map's hover names.
pub fn hold_field(world: &World, me: PlayerId, system: u32) -> Option<InhibitorField> {
    world
        .holding_fields(me, system)
        .into_iter()
        .max_by_key(|f| (f.radius, std::cmp::Reverse(f.inhibitor)))
}

/// What the selected inhibitor's card says (task 257): its tier and radius, what it does, and
/// the next research that widens it.
pub fn inhibitor_help(world: &World, inhibitor: EntityId) -> Option<String> {
    let e = world.entity(inhibitor)?;
    let rule = world.rules().entity_types[&e.type_id].inhibitor.as_ref()?;
    let system = world.body(e.pos.body)?.system;
    let field = world
        .inhibitor_fields(system)
        .into_iter()
        .find(|f| f.inhibitor == inhibitor);
    let mut help = match &field {
        Some(field) => format!(
            "Field: {} · enemy ships neither jump out of nor into it, and charge {} % longer in \
             this system",
            match tier(world, field) {
                Tier::Solar => "solar, the whole system".to_owned(),
                tier => format!(
                    "{}, {} tiles around {}",
                    tier.name(),
                    tiles(field.radius),
                    body_name(world, field)
                ),
            },
            rule.charge_pct.max(0)
        ),
        None => "Not working: no field".to_owned(),
    };
    if rule.arrival_damage > 0 {
        help.push_str(&format!(
            " · a jump aimed near its planet is struck for {} hit points",
            rule.arrival_damage
        ));
    }
    if let Some(next) = next_research(world, e.owner, e.type_id) {
        help.push_str(&format!(" · {next} widens it"));
    }
    Some(help)
}

/// The name of the first research `owner` has not done whose modifiers widen the field of
/// inhibitors of `type_id`, in research id order.
fn next_research(world: &World, owner: PlayerId, type_id: rom_rules::DefId) -> Option<String> {
    let rules = world.rules();
    let done = world.players().find(|p| p.id == owner)?;
    rules
        .techs
        .keys()
        .filter(|tech| done.techs.get(tech).is_none_or(|level| *level == 0))
        .find(|tech| {
            rules.modifiers.get(tech).into_iter().flatten().any(|m| {
                m.stat_key == "field_radius"
                    && m.value > 0
                    && m.target_def_id.is_none_or(|t| t == type_id)
                    && m.target_tag_id
                        .is_none_or(|tag| rules.has_tag(type_id, tag))
            })
        })
        .map(|tech| rules.def(*tech).name.clone())
}

/// The notice for an enemy field that holds the person's ships (task 257); `leg_ticks` is how
/// long they fly to or from its boundary, if known.
pub fn notice_dialog(
    world: &World,
    me: PlayerId,
    field: &InhibitorField,
    leg_ticks: Option<u64>,
) -> HudNoticeDialog {
    let rule = world
        .entity(field.inhibitor)
        .and_then(|e| world.rules().entity_types[&e.type_id].inhibitor.clone());
    let charge = rule.as_ref().map_or(0, |r| r.charge_pct.max(0));
    let owner = crate::ascension_view::player_name(world, me, field.owner);
    let planet = body_name(world, field);
    let system = system_name(world, field.system);
    let about = leg_ticks.map_or_else(String::new, |ticks| {
        let seconds = ticks.div_ceil(u64::from(crate::sim_thread::TICKS_PER_SECOND));
        format!(" (about {seconds} s here)")
    });
    let solar = tier(world, field) == Tier::Solar;
    let (held, out, edge) = if solar {
        (
            format!(
                "{owner} hold the whole {system} system (solar field) with a jump inhibitor on \
                 {planet}."
            ),
            "they fly to the edge of the system first",
            "the edge",
        )
    } else {
        (
            format!(
                "{owner} hold {} with a jump inhibitor.",
                field_phrase(world, field)
            ),
            "they fly out of it first",
            "its edge",
        )
    };
    let mut text = format!(
        "{held} Your ships cannot jump inside it: {out}{about}, charge {charge} % longer in the \
         {system} system, and come in at {edge} too."
    );
    if let Some(rule) = rule.filter(|r| r.arrival_damage > 0) {
        text.push_str(&format!(
            " Ships jumping in close to {planet} are struck for {} hit points.",
            thousands(rule.arrival_damage)
        ));
    }
    HudNoticeDialog {
        title: "Enemy jump inhibitor".to_owned(),
        text,
        heading: "What to do".to_owned(),
        advice: vec![
            "Destroy the inhibitor: bombard it with cruisers or battleships, or land troops from \
             a transport."
                .to_owned(),
            "Or jump to the edge or to another planet of the system, out of its strike.".to_owned(),
        ],
        buttons: vec![
            "Show the inhibitor".to_owned(),
            "Select ships to attack it".to_owned(),
            "OK".to_owned(),
        ],
    }
}

/// A number with a thin space between thousands, "1 000".
fn thousands(value: i64) -> String {
    let digits = value.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(c);
    }
    if value < 0 { format!("-{out}") } else { out }
}

/// Where "Show the inhibitor" flies the camera: to the inhibitor on its planet.
pub fn show_trip(world: &World, inhibitor: EntityId) -> Option<Trip> {
    let e = world.entity(inhibitor)?;
    let place = world
        .body(e.pos.body)
        .map_or_else(String::new, |b| b.name.clone());
    Some(Trip {
        at: e.pos,
        caption: Some(format!("To the jump inhibitor on {place}")),
        select: None,
    })
}

/// The ships "Select ships to attack it" selects: those of `me` in `system`, in its plane, in a
/// planet's orbit or landed on a planet there, by id.
pub fn ships_in_system(world: &World, me: PlayerId, system: u32) -> Vec<EntityId> {
    world
        .entities()
        .filter(|e| e.owner == me && e.hp > 0 && e.container_id.is_none())
        .filter(|e| world.is_spacecraft_type(e.type_id))
        .filter(|e| {
            world.ship_system(e) == Some(system)
                || world
                    .orbit(e.id)
                    .and_then(|o| world.body(o.body))
                    .is_some_and(|b| b.system == system)
        })
        .map(|e| e.id)
        .collect()
}

/// The notice the person is shown: the dialog, and the inhibitor and system its buttons act on.
#[derive(Clone, Debug, PartialEq)]
pub struct FieldNotice {
    /// What it says.
    pub dialog: HudNoticeDialog,
    /// The inhibitor.
    pub inhibitor: EntityId,
    /// Its system.
    pub system: u32,
}

impl FieldNotice {
    /// The notice for the field `me` is held by in `system` (the widest), as the `hud
    /// inhibitor-notice` script step opens it: with the time of a ship flying from its planet.
    pub fn of_system(world: &World, me: PlayerId, system: u32) -> Option<Self> {
        let field = hold_field(world, me, system)?;
        let ticks = leg_from_planet(world, me, &field);
        Some(Self {
            dialog: notice_dialog(world, me, &field, ticks),
            inhibitor: field.inhibitor,
            system,
        })
    }

    /// The notice for the first enemy field `me` knows of in any system.
    pub fn any(world: &World, me: PlayerId) -> Option<Self> {
        let mut systems: Vec<u32> = world
            .jump_inhibitors()
            .filter(|(e, _)| world.enemies(me, e.owner))
            .filter_map(|(e, _)| world.body(e.pos.body).map(|b| b.system))
            .collect();
        systems.sort_unstable();
        systems
            .into_iter()
            .find_map(|system| Self::of_system(world, me, system))
    }
}

/// Ticks the slowest ship of `me` in the field's system takes to fly out of it toward the
/// system's first route; `None` without a ship there or a way out.
fn leg_from_planet(world: &World, me: PlayerId, field: &InhibitorField) -> Option<u64> {
    let toward = world.routes().iter().find_map(|r| {
        if r.system_a == field.system {
            Some(r.system_b)
        } else if r.system_b == field.system {
            Some(r.system_a)
        } else {
            None
        }
    })?;
    let goal = world.jump_exit(me, field.system, field.centre, toward)?;
    let speed = ships_in_system(world, me, field.system)
        .into_iter()
        .filter_map(|id| world.entity(id))
        .filter_map(|e| world.rules().entity_types[&e.type_id].movement.as_ref())
        .map(|m| m.speed)
        .filter(|s| *s > 0)
        .min()?;
    Some(
        goal.distance(field.centre) * u64::from(crate::sim_thread::TICKS_PER_SECOND) / speed as u64,
    )
}

/// Watches the person's ships for the edge rule (task 257): an event line each time it applies
/// to an order, and the notice the first time for each system and inhibitor.
#[derive(Debug, Default)]
pub struct FieldWatch {
    /// (system, inhibitor) pairs the notice has been shown for.
    noticed: BTreeSet<(u32, EntityId)>,
    /// The orders already told, by (issued tick, system, inbound): ships ordered together are
    /// told once.
    told: BTreeSet<(u64, u32, bool)>,
    started: bool,
}

impl FieldWatch {
    /// The event lines for orders of `me` the rule newly applies to, and the notice to open if
    /// one applies in a system and for an inhibitor not yet shown. The first call only
    /// remembers.
    pub fn update(&mut self, world: &World, me: PlayerId) -> (Vec<Notice>, Option<FieldNotice>) {
        let mut lines = Vec::new();
        let mut notice = None;
        for e in world.entities().filter(|e| e.owner == me) {
            let Some(leg) = world.field_leg(e.id) else {
                continue;
            };
            let Some(system) = world.system_space(e.pos.body) else {
                continue;
            };
            let Some(order) = e.orders().front() else {
                continue;
            };
            // The field the ship flies out of, or the one its jump was aimed into.
            let at: Pos = if leg.inbound { leg.goal } else { e.pos };
            let fields = world.holding_fields(me, system);
            let Some(field) = fields
                .iter()
                .find(|f| f.covers(at))
                .or_else(|| fields.first())
                .copied()
            else {
                continue;
            };
            let key = (order.issued_tick, system, leg.inbound);
            if self.started && self.told.insert(key) {
                lines.push(Notice {
                    text: edge_line(world, &field, leg.inbound, leg.to_edge),
                    about: Some(e.id),
                });
            } else {
                self.told.insert(key);
            }
            if notice.is_none() && self.noticed.insert((system, field.inhibitor)) && self.started {
                notice = Some(FieldNotice {
                    dialog: notice_dialog(world, me, &field, Some(leg.ticks)),
                    inhibitor: field.inhibitor,
                    system,
                });
            }
        }
        self.started = true;
        (lines, notice)
    }

    /// Marks the notice for `system` and `inhibitor` shown (the script's step opened it).
    pub fn shown(&mut self, system: u32, inhibitor: EntityId) {
        self.noticed.insert((system, inhibitor));
    }
}

/// The event line for ships the edge rule applies to: "Ships flying to the edge of Sol to jump
/// (enemy inhibitor)".
pub fn edge_line(world: &World, field: &InhibitorField, inbound: bool, to_edge: bool) -> String {
    let system = system_name(world, field.system);
    let solar = tier(world, field) == Tier::Solar;
    match (inbound, to_edge || solar) {
        (false, true) => format!("Ships flying to the edge of {system} to jump (enemy inhibitor)"),
        (false, false) => format!(
            "Ships flying out of the field around {} to jump (enemy inhibitor)",
            body_name(world, field)
        ),
        (true, true) => format!("Ships flying in from the edge of {system} (enemy inhibitor)"),
        (true, false) => format!(
            "Ships flying in from the edge of the field around {} (enemy inhibitor)",
            body_name(world, field)
        ),
    }
}

/// The selected ship's card line on a field leg (task 257): "Flying to the system edge to
/// jump: 32 s", "Flying out of the inhibitor field to jump: 6 s", "Flying in from the edge:
/// 20 s".
pub fn leg_line(world: &World, ship: EntityId) -> Option<String> {
    let leg = world.field_leg(ship)?;
    let seconds = leg
        .ticks
        .div_ceil(u64::from(crate::sim_thread::TICKS_PER_SECOND));
    Some(match (leg.inbound, leg.to_edge) {
        (true, _) => format!("Flying in from the edge: {seconds} s"),
        (false, true) => format!("Flying to the system edge to jump: {seconds} s"),
        (false, false) => format!("Flying out of the inhibitor field to jump: {seconds} s"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::selection::PLAYER;
    use rom_sim::Command;

    /// A universe match with an enemy jump inhibitor on player one's home planet and two of
    /// player one's frigates beside the planet: the world, the inhibitor, the home system, a
    /// neighbouring system and the frigates.
    fn held_home() -> (crate::match_setup::Match, EntityId, u32, u32, [EntityId; 2]) {
        let (content, mut game) = crate::match_setup::universe_game_for_tests();
        let world = &mut game.world;
        let rules = world.rules().clone();
        let id = |k: &str| rules.id_of(k).unwrap();
        let home = world.home_body(PLAYER).unwrap();
        let system = world.body(home).unwrap().system;
        let foe = world
            .players()
            .map(|p| p.id)
            .find(|p| world.enemies(PLAYER, *p) && *p != PlayerId(0))
            .unwrap();
        let city = world
            .entities()
            .find(|e| e.owner == PLAYER && e.pos.body == home)
            .unwrap()
            .pos;
        let inhibitor = [(12_000, 0), (0, 12_000), (-12_000, 0), (0, -12_000)]
            .into_iter()
            .find_map(|(dx, dy)| {
                world
                    .place_for_setup(id("bld.jump_inhibitor"), foe, world.offset(city, dx, dy))
                    .ok()
            })
            .expect("room for the inhibitor");
        let other = content
            .universe
            .routes
            .iter()
            .find_map(|r| {
                (r.system_a == system)
                    .then_some(r.system_b)
                    .or((r.system_b == system).then_some(r.system_a))
            })
            .unwrap();
        let beside = world.body_position(home).unwrap();
        let ships = [0, 1].map(|_| {
            world
                .spawn(id("unit.space_frigate"), PLAYER, beside)
                .unwrap()
        });
        (game, inhibitor, system, other, ships)
    }

    fn travel(world: &mut World, ship: EntityId, to: Pos) {
        world
            .submit(Command {
                player: PLAYER,
                executor: ship,
                kind: "travel".into(),
                subject: None,
                target_entity: None,
                target_pos: Some(to),
                queue: false,
                text: None,
                facing: None,
            })
            .unwrap();
    }

    /// The notice names who holds the field, its tier and radius, the time out and the strike,
    /// and what to do; it opens once for the system and inhibitor, while each order flying out
    /// gets its event line; its buttons show the inhibitor and select the ships there.
    #[test]
    fn the_notice_opens_once_per_system_and_inhibitor_and_its_buttons_act_on_it() {
        let (mut game, inhibitor, system, other, [first, second]) = held_home();
        let world = &mut game.world;
        let mut watch = FieldWatch::default();
        assert_eq!(watch.update(world, PLAYER), (Vec::new(), None));
        let away = world.system_edge(other, system).unwrap();
        travel(world, first, away);
        let mut lines = Vec::new();
        let mut notices = Vec::new();
        for _ in 0..40 {
            world.step();
            let (l, n) = watch.update(world, PLAYER);
            lines.extend(l);
            notices.extend(n);
        }
        assert_eq!(notices.len(), 1, "{notices:?}");
        let notice = &notices[0];
        assert_eq!((notice.inhibitor, notice.system), (inhibitor, system));
        let owner = world.entity(inhibitor).unwrap().owner;
        let who = crate::ascension_view::player_name(world, PLAYER, owner);
        let planet = world
            .body(world.home_body(PLAYER).unwrap())
            .unwrap()
            .name
            .clone();
        let dialog = &notice.dialog;
        assert_eq!(dialog.title, "Enemy jump inhibitor");
        assert!(
            dialog.text.starts_with(&format!(
                "{who} hold an 8-tile field around {planet} (planetary) with a jump inhibitor."
            )),
            "{}",
            dialog.text
        );
        for words in [
            "Your ships cannot jump inside it: they fly out of it first (about ",
            " s here), charge 50 % longer in the ",
            &format!("Ships jumping in close to {planet} are struck for 1 000 hit points."),
        ] {
            assert!(dialog.text.contains(words), "{words} in {}", dialog.text);
        }
        assert_eq!(dialog.heading, "What to do");
        assert!(dialog.advice[0].starts_with("Destroy the inhibitor: bombard it"));
        assert!(dialog.advice[1].starts_with("Or jump to the edge or to another planet"));
        assert_eq!(
            dialog.buttons,
            ["Show the inhibitor", "Select ships to attack it", "OK"]
        );
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert_eq!(
            lines[0].text,
            format!("Ships flying out of the field around {planet} to jump (enemy inhibitor)")
        );
        // The ship's card says so while it flies out.
        let card = leg_line(world, first).expect("on its way out");
        assert!(
            card.starts_with("Flying out of the inhibitor field to jump: "),
            "{card}"
        );
        // A second order: its own event line, but no second notice.
        travel(world, second, away);
        let mut again = Vec::new();
        for _ in 0..40 {
            world.step();
            let (l, n) = watch.update(world, PLAYER);
            again.extend(l);
            assert!(
                n.is_none(),
                "the notice opens once per system and inhibitor"
            );
        }
        assert_eq!(again.len(), 1, "{again:?}");
        // "Show the inhibitor" flies to it; "Select ships to attack it" takes the ships there.
        let trip = show_trip(world, inhibitor).unwrap();
        assert_eq!(trip.at, world.entity(inhibitor).unwrap().pos);
        let ships = ships_in_system(world, PLAYER, system);
        assert!(
            ships.contains(&first) && ships.contains(&second),
            "{ships:?}"
        );
        assert!(
            ships
                .iter()
                .all(|s| world.entity(*s).unwrap().owner == PLAYER)
        );
        // The script's step opens the same notice.
        let opened = FieldNotice::of_system(world, PLAYER, system).unwrap();
        assert_eq!(opened.inhibitor, inhibitor);
        assert_eq!(FieldNotice::any(world, PLAYER).unwrap().system, system);
    }

    /// The field's ring is known to its owner and to whoever explored the ground it stands on;
    /// its label names the tier and the radius; the inhibitor's card names the next research.
    #[test]
    fn the_ring_label_and_card_name_the_tier() {
        let (game, inhibitor, system, _, _) = held_home();
        let world = &game.world;
        let owner = world.entity(inhibitor).unwrap().owner;
        let field = world
            .inhibitor_fields(system)
            .into_iter()
            .find(|f| f.inhibitor == inhibitor)
            .unwrap();
        assert_eq!(tier(world, &field), Tier::Planetary);
        let name = world
            .rules()
            .def(world.players().find(|p| p.id == owner).unwrap().faction)
            .name
            .clone();
        assert_eq!(
            field_label(world, &field),
            format!("Jump inhibitor field ({name}): planetary, 8 tiles")
        );
        for viewer in [owner, PLAYER] {
            let views = field_views(world, viewer);
            let view = views.iter().find(|v| v.system == system).expect("known");
            assert_eq!(view.enemy, viewer == PLAYER);
            assert!(!view.solar && (view.reaches - 8.0 / 6.0).abs() < 1e-3);
        }
        let card = inhibitor_help(world, inhibitor).unwrap();
        assert!(
            card.starts_with("Field: planetary, 8 tiles around ")
                && card.contains("charge 50 % longer")
                && card.ends_with("Wider Orbit Inhibition Field widens it"),
            "{card}"
        );
    }
}
