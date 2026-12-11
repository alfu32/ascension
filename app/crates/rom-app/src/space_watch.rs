// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! What the space ages and ascended play give the event log (task 240): a starship launched, a
//! charged jump, a colony founded, a resource world claimed, the ascension and the path chosen,
//! the avatar and its fights, each power used, a stellarator placed, dialed and travelled
//! through. It only reads the world and says what is new since its last look, as
//! `(kind, detail)` pairs the event log writes; the narration and the camera director take
//! their cue from the same moments.

use std::collections::{BTreeMap, BTreeSet};

use rom_sim::{AlertKind, BodyId, EntityId, PlayerId, PlayerStatus, Pos, Side, World};

/// One new moment: the event kind, its words, and where it is (for the camera).
pub type Moment = (&'static str, String, Option<Pos>);

/// Remembers what was seen, to name only what is new.
#[derive(Debug, Default)]
pub struct SpaceWatch {
    started: bool,
    starships: BTreeSet<EntityId>,
    jumps: BTreeSet<EntityId>,
    colonies: BTreeSet<BodyId>,
    claimed: BTreeSet<BodyId>,
    status: Option<PlayerStatus>,
    side: Option<Side>,
    avatar: Option<EntityId>,
    powers: BTreeMap<&'static str, u32>,
    rings: BTreeSet<EntityId>,
    links: BTreeSet<EntityId>,
    seen_alert: u64,
    /// The tick each kind of moment was last told, so a fleet of launches is not a flood.
    told: BTreeMap<&'static str, u64>,
}

/// Game ticks between two moments of a kind that comes in crowds: a minute (starships, jumps)
/// or half of one (claims).
fn spacing(kind: &str) -> u64 {
    match kind {
        "starship" | "jump" => 1_200,
        "claim" => 600,
        _ => 0,
    }
}

fn power_counts(world: &World, me: PlayerId) -> Vec<(&'static str, u32)> {
    if let Some(good) = world.good_progress(me) {
        vec![
            ("terraform", good.terraformed),
            ("create_body", good.created_living),
            ("create_star", good.stars),
        ]
    } else if let Some(evil) = world.evil_progress(me) {
        vec![
            ("destroy_city", evil.cities),
            ("destroy_planet", evil.planets),
            ("destroy_system", evil.systems),
        ]
    } else {
        Vec::new()
    }
}

impl SpaceWatch {
    /// The new moments of `me` since the last look. The first look only remembers.
    pub fn look(&mut self, world: &World, me: PlayerId) -> Vec<Moment> {
        let rules = world.rules();
        let mut out: Vec<Moment> = Vec::new();
        let first = !std::mem::replace(&mut self.started, true);
        let body_name = |body: BodyId| {
            world
                .body(body)
                .map_or_else(|| "a world".to_owned(), |b| b.name.clone())
        };
        // Starships launched: a spacecraft of mine that has left the ground.
        for e in world
            .entities()
            .filter(|e| e.owner == me && world.is_spacecraft_type(e.type_id))
        {
            let up = world.airborne(e.id) || world.system_space(e.pos.body).is_some();
            if up && self.starships.insert(e.id) && !first {
                let name = rules.def(e.type_id).name.to_lowercase();
                out.push(("starship", format!("{name} launched"), Some(e.pos)));
            }
        }
        // Charged jumps: a ship of mine that sets out along a route.
        for transit in world.transits().filter(|t| t.entity.owner == me) {
            if self.jumps.insert(transit.entity.id) && !first {
                let to = world
                    .systems()
                    .iter()
                    .find(|s| s.id == transit.destination)
                    .map_or("another star", |s| s.name.as_str());
                out.push(("jump", format!("jump to {to}"), Some(transit.entity.pos)));
            }
        }
        // Colonies: a city on a body where I had none; resource worlds claimed.
        let mut bodies = BTreeSet::new();
        for e in world.entities().filter(|e| e.owner == me) {
            if rules
                .entity_types
                .get(&e.type_id)
                .is_some_and(|t| t.territory.as_ref().is_some_and(|t| t.is_city))
            {
                bodies.insert(e.pos.body);
                if !self.colonies.is_empty() && !self.colonies.contains(&e.pos.body) && !first {
                    out.push((
                        "colony",
                        format!("colony on {}", body_name(e.pos.body)),
                        Some(e.pos),
                    ));
                }
            }
        }
        if !bodies.is_empty() {
            self.colonies.extend(bodies);
        }
        for (body, owner) in world.claims() {
            if owner == me && self.claimed.insert(body) && !first {
                let at = world.body_position(body);
                out.push(("claim", format!("claimed {}", body_name(body)), at));
            }
        }
        // The ascension, the path and the avatar.
        let status = world.player_status(me);
        if status != self.status {
            if status == Some(PlayerStatus::Ascended) && !first {
                out.push(("ascend", "ascended".into(), None));
            }
            self.status = status;
        }
        let side = world.side(me);
        if side != self.side {
            if let Some(side) = side {
                out.push(("ascend", format!("chose the {} path", side.key()), None));
            }
            self.side = side;
        }
        let avatar = world.avatar(me);
        if avatar != self.avatar {
            if let Some(entity) = avatar.and_then(|id| world.entity(id)) {
                let name = rules.def(entity.type_id).name.to_lowercase();
                out.push(("avatar", format!("my avatar, a {name}"), Some(entity.pos)));
            }
            self.avatar = avatar;
        }
        // An avatar in a fight: a blow struck or taken by an avatar.
        let mut newest = self.seen_alert;
        let mut fight = None;
        for alert in world.alerts().iter().filter(|a| a.tick > self.seen_alert) {
            newest = newest.max(alert.tick);
            if let AlertKind::Attack {
                victim, attacker, ..
            } = &alert.kind
                && world.is_avatar(*victim)
                && (*attacker == me || alert.player == me)
            {
                fight = Some(alert.pos);
            }
        }
        self.seen_alert = newest;
        if let Some(pos) = fight
            && !first
        {
            out.push(("avatar", "avatar fight".into(), Some(pos)));
        }
        // Each power used.
        for (key, count) in power_counts(world, me) {
            let before = self.powers.insert(key, count);
            if before.is_some_and(|b| count > b) {
                out.push(("power", key.into(), None));
            }
        }
        // Stellarators: placed by me, dialed by me.
        for (id, ring) in world.stellarators() {
            if self.rings.insert(id) && ring.by == me && !first {
                out.push((
                    "stellarator",
                    "placed".into(),
                    world.entity(id).map(|e| e.pos),
                ));
            }
        }
        for (id, link) in world.stellarator_links() {
            if self.links.insert(id) && link.player == me && !first {
                out.push((
                    "stellarator",
                    "dialed".into(),
                    world.entity(id).map(|e| e.pos),
                ));
            }
        }
        // A crowd of one kind is told once a minute; the rest are still remembered above.
        let tick = world.tick();
        out.retain(|(kind, _, _)| {
            let gap = spacing(kind);
            let fresh = gap == 0
                || self
                    .told
                    .get(kind)
                    .is_none_or(|last| tick.saturating_sub(*last) >= gap);
            if fresh {
                self.told.insert(kind, tick);
            }
            fresh
        });
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A watch names nothing on its first look, and nothing new in a world that did not change.
    #[test]
    fn a_watch_names_only_what_is_new() {
        let (_, game) = crate::match_setup::universe_game_for_tests();
        let mut watch = SpaceWatch::default();
        let first = watch.look(&game.world, crate::selection::PLAYER);
        assert!(
            first
                .iter()
                .all(|(kind, _, _)| *kind != "colony" && *kind != "power"),
            "{first:?}"
        );
        assert!(watch.look(&game.world, crate::selection::PLAYER).is_empty());
    }
}
