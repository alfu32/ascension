// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Generating a planet at random (task 258): on a planet it may paint, an ascended player of the
//! good replaces the whole surface (terrain, heights and deposits) with a new random world made by
//! the planet generator of the match's map style (`docs/bringing-life.md`, "Generating at
//! random"). The generator lives in `rom-mapgen`, which depends on this crate, so the simulation
//! calls it through a hook installed when the match is set up ([`World::set_surface_generator`]).

use crate::{BodyId, EntityId, Order, PlayerId, SimError, Topology, World};
use rom_rules::{ClaimMode, DefId, Layer, Rules};
use std::collections::BTreeSet;

/// The order that replaces a planet's surface with a new random world: no executor, the target
/// is the planet's marker.
pub const REGENERATE: &str = "regenerate";

/// One planet's surface made by a [`SurfaceGenerator`], every array in the surface's dense tile
/// order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneratedSurface {
    /// Terrain definition per tile.
    pub terrain: Vec<DefId>,
    /// Height 0..=255 per tile on the generator's own scale.
    pub heights: Vec<u8>,
    /// The generator's sea level on that scale: water lies below it, ground at or above it.
    pub sea: u8,
    /// Deposit nodes: their type and tile index, in the order they are to be set.
    pub nodes: Vec<(DefId, usize)>,
}

/// Makes one planet's surface from the rules, the map style, the face size and a seed. It must
/// be deterministic, integers only: the same inputs give the same surface on every machine.
pub type SurfaceGenerator = fn(&Rules, DefId, u32, u64) -> Result<GeneratedSurface, String>;

impl World {
    /// Installs the generator the `regenerate` order calls, with the match's map style. A world
    /// without one refuses the order ([`SimError::NoSurfaceGenerator`]). Not hashed, not saved:
    /// whoever builds or loads a world for play installs it.
    pub fn set_surface_generator(&mut self, style: DefId, generator: SurfaceGenerator) {
        self.surface_generator = Some((generator, style));
    }

    /// Whether a surface generator is installed.
    pub fn has_surface_generator(&self) -> bool {
        self.surface_generator.is_some()
    }

    /// Whether `player` may generate `body` at random now: where it may paint
    /// ([`World::paint_check`]), in a world with a surface generator.
    pub fn regenerate_check(&self, player: PlayerId, body: BodyId) -> Result<(), SimError> {
        self.paint_check(player, body)?;
        if self.surface_generator.is_none() {
            return Err(SimError::NoSurfaceGenerator);
        }
        Ok(())
    }

    /// Applies a queued `regenerate`: draws a seed from the simulation's generator, has the hook
    /// make a world of the planet's size and lays it like a stroke over every tile. The deposits
    /// of the old surface go; tiles under a building or a unit keep their ground; the new
    /// deposits are set on free land. Fails (and is counted) if that is no longer possible.
    pub(crate) fn apply_regenerate(&mut self, order: &Order) {
        let Some(body) = order.target_entity.and_then(|m| self.body_of_marker(m)) else {
            self.stats.orders_failed += 1;
            return;
        };
        let Some((generator, style)) = self
            .surface_generator
            .filter(|_| self.regenerate_check(order.player, body).is_ok())
        else {
            self.stats.orders_failed += 1;
            return;
        };
        let Topology::Cube(cube) = self.geo(body).topology else {
            self.stats.orders_failed += 1;
            return;
        };
        let seed = (u64::from(self.rng.next_u32()) << 32) | u64::from(self.rng.next_u32());
        let made = match generator(&self.rules, style, cube.n, seed) {
            Ok(made) if self.fits(&made, cube.len()) => made,
            _ => {
                self.stats.orders_failed += 1;
                return;
            }
        };
        self.lay_surface(body, &made);
        let living = self.life.living.get_mut(&body).expect("checked living");
        living.strokes += 1;
        living.generations += 1;
        self.stats.orders_done += 1;
    }

    /// Whether a generated surface covers `tiles` tiles with terrains and deposits of the rules.
    fn fits(&self, made: &GeneratedSurface, tiles: usize) -> bool {
        made.terrain.len() == tiles
            && made.heights.len() == tiles
            && made
                .terrain
                .iter()
                .all(|t| self.rules.terrains.contains_key(t))
            && made.nodes.iter().all(|(node, i)| {
                *i < tiles
                    && self
                        .rules
                        .entity_types
                        .get(node)
                        .is_some_and(|et| et.node.is_some())
            })
    }

    /// Lays a generated surface over `body`: its old deposits leave, every tile not held by a
    /// building or a unit takes the new terrain and height (water below the sea, ground above
    /// it), then the new deposits are set on free land.
    fn lay_surface(&mut self, body: BodyId, made: &GeneratedSurface) {
        // The deposits a brush sets (those not held from orbit), unless carried.
        let deposits: Vec<EntityId> = self
            .entities()
            .filter(|e| e.pos.body == body && e.container_id.is_none())
            .filter(|e| {
                self.rules.entity_types[&e.type_id]
                    .node
                    .as_ref()
                    .is_some_and(|n| n.claim_mode != ClaimMode::Presence)
            })
            .map(|e| e.id)
            .collect();
        for id in deposits {
            self.despawn(id).expect("live deposit");
        }
        let geo = self.geo(body).clone();
        let held: BTreeSet<usize> = self
            .entities()
            .filter(|e| e.pos.body == body)
            .filter_map(|e| geo.pos_index(e.pos))
            .collect();
        let sea = i64::from(self.sea_height());
        let ground = self.ground_height();
        let their_sea = i64::from(made.sea);
        let slot = self.slot(body);
        let rules = std::sync::Arc::clone(&self.rules);
        let is_ground = |t: DefId| rules.terrains[&t].layer == Layer::Ground;
        let surface = &mut self.surfaces[slot];
        let living = self.life.living.get_mut(&body).expect("checked living");
        let mut ground_delta: i64 = 0;
        for (i, (&terrain, &h)) in made.terrain.iter().zip(&made.heights).enumerate() {
            if held.contains(&i) || surface.pathing.occupancy[i] > 0 {
                continue;
            }
            let h = i64::from(h);
            // The generator's scale onto the planet's: its ground from the ground height up,
            // its water from the bottom to just under the sea.
            let height = if is_ground(terrain) {
                ground + (h - their_sea).max(0) * (255 - ground) / (255 - their_sea).max(1)
            } else {
                h.min(their_sea - 1).max(0) * (sea - 1) / (their_sea - 1).max(1)
            };
            let old = surface.map.terrain[i];
            if is_ground(old) != is_ground(terrain) {
                ground_delta += if is_ground(terrain) { 1 } else { -1 };
            }
            surface.map.terrain[i] = terrain;
            living.heights[i] = height.clamp(0, 255) as u8;
        }
        surface.pathing.refresh_terrain(&rules, &surface.map);
        self.victory.ownable_tiles = self
            .victory
            .ownable_tiles
            .saturating_add_signed(ground_delta);
        for &(node, index) in &made.nodes {
            let reach = self.node_reach(node);
            self.paint_node(body, index, node, reach, &held);
        }
    }
}
