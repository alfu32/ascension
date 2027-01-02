// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Open worlds (task 260): a network match whose free slots are dormant players. A dormant
//! player owns nothing, sees nothing, gives no orders and counts in no victory, score or
//! report until a person takes the slot; the start site of every slot is planned when the map
//! is made. A defeated player of an open world is reset to dormant. The world never ends: an
//! ascended win is recorded and the world goes on.

use std::collections::BTreeMap;

use crate::{BodyId, Player, PlayerId, PlayerStatus, Pos, SimError, World};

/// Rings of points a city spacing apart around the planned sites that the start search looks
/// around once the sites themselves have no room.
const OPEN_SITE_RINGS: i64 = 3;

/// The eight directions of a ring, in a fixed order.
const RING_DIRECTIONS: [(i64, i64); 8] = [
    (1, 0),
    (1, 1),
    (0, 1),
    (-1, 1),
    (-1, 0),
    (-1, -1),
    (0, -1),
    (1, -1),
];

/// The open-world state of a match.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OpenWorld {
    /// The start site planned for every slot when the map was made, in player order.
    pub sites: Vec<(PlayerId, Pos)>,
    /// The record each slot that may be dormant starts from: team, faction, age, resources and
    /// technologies as the setup gave them.
    pub fresh: BTreeMap<PlayerId, Player>,
    /// Ascended wins, in the order they were reached: the winner and the tick.
    pub wins: Vec<(PlayerId, u64)>,
}

impl World {
    /// Makes the match an open world before the first tick: `sites` is the start site planned
    /// for every non-neutral player, in player order; the players of `dormant` own nothing and
    /// are dormant until a slot entry wakes them. Their setup record is kept for a fresh start.
    pub fn set_open_world(
        &mut self,
        sites: Vec<Pos>,
        dormant: &[PlayerId],
    ) -> Result<(), SimError> {
        let players: Vec<PlayerId> = self
            .players
            .keys()
            .copied()
            .filter(|p| *p != PlayerId(0))
            .collect();
        if self.tick != 0 || sites.len() != players.len() {
            return Err(SimError::InvalidOptions);
        }
        if dormant.iter().any(|p| {
            *p == PlayerId(0)
                || !self.players.contains_key(p)
                || self.entities().any(|e| e.owner == *p)
        }) {
            return Err(SimError::InvalidPlayer);
        }
        self.victory.options.open_world = true;
        self.victory.open.sites = players.into_iter().zip(sites).collect();
        for player in dormant {
            self.victory
                .open
                .fresh
                .insert(*player, self.players[player].clone());
            self.victory.statuses.insert(*player, PlayerStatus::Dormant);
            self.tally.players.remove(player);
            self.hide_terrain(*player);
        }
        Ok(())
    }

    /// Whether the match is an open world (task 260).
    pub fn is_open_world(&self) -> bool {
        self.victory.options.open_world
    }

    /// The open-world state: the planned sites, the fresh records and the ascended wins.
    pub fn open_world(&self) -> &OpenWorld {
        &self.victory.open
    }

    /// Whether `player` is a dormant slot of an open world.
    pub fn is_dormant(&self, player: PlayerId) -> bool {
        self.player_status(player) == Some(PlayerStatus::Dormant)
    }

    /// The home of a slot: its race's home planet, else the planet its planned site is on.
    pub fn slot_home(&self, player: PlayerId) -> Option<BodyId> {
        self.home_body(player).or_else(|| {
            self.victory
                .open
                .sites
                .iter()
                .find(|(p, _)| *p == player)
                .map(|(_, site)| site.body)
        })
    }

    /// Where a dormant slot's city would stand if it woke now: at the first planned site of
    /// its home that is free (no other player's building within the city spacing), in planned
    /// order; else at the first spot the city site search finds near a planned site, looking
    /// out from the sites in rings a city spacing apart; else the refusal in words.
    pub fn open_start_site(&self, player: PlayerId) -> Result<Pos, String> {
        if !self.is_dormant(player) {
            return Err(format!("player {} is not a free slot", player.0));
        }
        let home = self
            .slot_home(player)
            .ok_or_else(|| format!("player {} has no home", player.0))?;
        let candidates: Vec<Pos> = self
            .victory
            .open
            .sites
            .iter()
            .filter(|(_, site)| site.body == home)
            .map(|(_, site)| *site)
            .collect();
        let spacing = self.rules.constant("city.spacing").unwrap_or(0).max(0);
        let free = |site: Pos| {
            let geo = self.geo(home);
            !self.entities().any(|e| {
                e.owner != player
                    && e.owner != PlayerId(0)
                    && e.pos.body == home
                    && self.rules.entity_types[&e.type_id].class == rom_rules::EntityClass::Building
                    && geo.within(site, e.pos, spacing)
            })
        };
        // The search looks this far around a point; a blocked site's nearest room may lie a
        // city spacing or more away, so it also looks around points in rings about the sites.
        let rings = (1..=OPEN_SITE_RINGS).flat_map(|ring| {
            candidates.iter().flat_map(move |site| {
                RING_DIRECTIONS
                    .iter()
                    .map(move |(dx, dy)| (*site, ring * dx * spacing, ring * dy * spacing))
            })
        });
        candidates
            .iter()
            .filter(|site| free(**site))
            .chain(candidates.iter())
            .copied()
            .chain(rings.map(|(site, dx, dy)| self.offset(site, dx, dy)))
            .find_map(|near| self.find_city_site(player, home, near))
            .ok_or_else(|| format!("no room for a new start on {}", self.body_name(home)))
    }

    /// A body's name, or its number when it has none.
    fn body_name(&self, body: BodyId) -> String {
        self.body(body)
            .map(|b| b.name.clone())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| format!("planet {}", body.0))
    }

    /// Wakes a dormant slot (the journal's slot-taken entry): it plays again from its setup
    /// record and knows the terrain of its home. The caller places the starting town.
    pub fn wake_slot(&mut self, player: PlayerId) -> Result<(), SimError> {
        if !self.is_dormant(player) {
            return Err(SimError::InvalidPlayer);
        }
        let fresh = self
            .victory
            .open
            .fresh
            .get(&player)
            .cloned()
            .ok_or(SimError::InvalidPlayer)?;
        self.players.insert(player, fresh);
        self.victory.statuses.insert(player, PlayerStatus::Playing);
        let tick = self.tick;
        let age = self.players[&player].age;
        self.tally
            .players
            .entry(player)
            .or_default()
            .ages
            .insert(age, tick);
        if let Some(home) = self.slot_home(player) {
            self.reveal_terrain(player, home);
        }
        Ok(())
    }

    /// Resets a defeated slot of an open world to dormant (the journal's slot-reset entry):
    /// whatever it still owns is removed, and its record, counters, contacts and explored
    /// terrain are cleared. Projectiles and remains stay as the simulation leaves them.
    pub fn reset_slot(&mut self, player: PlayerId) -> Result<(), SimError> {
        if !self.is_open_world()
            || self.player_status(player) != Some(PlayerStatus::Defeated)
            || !self.victory.open.fresh.contains_key(&player)
        {
            return Err(SimError::InvalidPlayer);
        }
        let owned: Vec<_> = self
            .entities()
            .filter(|e| e.owner == player)
            .map(|e| e.id)
            .collect();
        for id in owned {
            // A passenger may have gone down with its carrier already.
            if self.entity(id).is_some() {
                self.despawn(id)?;
            }
        }
        let fresh = self.victory.open.fresh[&player].clone();
        self.ascension.origins.insert(player, fresh.faction);
        self.players.insert(player, fresh);
        self.victory.statuses.insert(player, PlayerStatus::Dormant);
        self.victory.land_owned.remove(&player);
        self.tally.players.remove(&player);
        self.tally.history.retain(|s| s.player != player);
        self.stats.kills.remove(&player);
        self.stats.losses.remove(&player);
        let c = &mut self.capture;
        c.capitals.remove(&player);
        c.holds.remove(&player);
        c.moves.remove(&player);
        c.move_ready.remove(&player);
        c.effects.retain(|(p, _), _| *p != player);
        let i = &mut self.intel;
        i.contacts.retain(|(a, b)| *a != player && *b != player);
        i.capitals.retain(|(a, b), _| *a != player && *b != player);
        i.surveys.retain(|(a, _)| *a != player);
        let t = &mut self.teams;
        t.requests.remove(&player);
        t.grace.retain(|(a, b), _| *a != player && *b != player);
        t.fights.retain(|(a, b), _| *a != player && *b != player);
        let a = &mut self.ascension;
        a.ascended.remove(&player);
        a.times.remove(&player);
        a.paths.remove(&player);
        self.income_remainders.retain(|(p, _), _| *p != player);
        self.gather_remainders.retain(|(p, _), _| *p != player);
        self.market.retain(|(p, _), _| *p != player);
        self.failures.remove(&player);
        self.suspended.remove(&player);
        self.hide_terrain(player);
        Ok(())
    }

    /// Forgets every tile `player` has explored, on every surface.
    fn hide_terrain(&mut self, player: PlayerId) {
        for surface in &mut self.surfaces {
            if let Some(vision) = surface.vision.players.get_mut(&player) {
                vision.explored.set_all(0);
            }
        }
    }

    /// In an open world, records the ascended wins reached (task 260): the world goes on.
    pub(crate) fn record_open_wins(&mut self) {
        let tick = self.tick;
        for player in self.ascended_victors() {
            if !self.victory.open.wins.iter().any(|(p, _)| *p == player) {
                self.victory.open.wins.push((player, tick));
            }
        }
    }
}
