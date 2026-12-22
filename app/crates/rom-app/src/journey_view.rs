// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The journey and the avatar's marks, from the application's side (task 253). When the
//! person's avatar appears on Empyrean the camera flies there (the render thread's journey, which
//! issues no order) with a caption naming where it goes, and the avatar is selected; a player who
//! descends gets the same journey back to its new home. The HUD carries the avatar's beacon and
//! the "Find my avatar" button, which (as its key does) flies the camera to the avatar and
//! selects it.

use rom_render::{HudBeacon, HudSnapshot, JourneyRequest, SurfacePos};
use rom_sim::{EntityId, PlayerId, PlayerStatus, Pos, World};

/// A journey to start: where it ends, its caption and what it selects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trip {
    /// The planet and the point the camera ends framed on.
    pub at: Pos,
    /// Where the camera goes, shown while it flies; none for a plain "Find my avatar".
    pub caption: Option<String>,
    /// Selected as the journey starts, so the person can give orders at its end.
    pub select: Option<EntityId>,
}

impl Trip {
    /// The render thread's request for this trip.
    pub fn request(&self) -> JourneyRequest {
        JourneyRequest {
            body: self.at.body.0,
            at: SurfacePos {
                face: self.at.face,
                x: i64::from(self.at.x),
                y: i64::from(self.at.y),
            },
        }
    }
}

/// Watches the person's player for the moments that start a journey: its avatar appearing on
/// Empyrean, and its descent.
#[derive(Clone, Debug, Default)]
pub struct JourneyWatch {
    avatar: Option<EntityId>,
    ascended: bool,
}

impl JourneyWatch {
    /// A watch that knows `me` as it is now: a loaded game starts no journey.
    pub fn new(world: &World, me: PlayerId) -> Self {
        Self {
            avatar: world.avatar(me),
            ascended: world.is_ascended(me),
        }
    }

    /// The journey to start since the last look, if any.
    pub fn update(&mut self, world: &World, me: PlayerId) -> Option<Trip> {
        let avatar = world.avatar(me);
        let ascended = world.is_ascended(me);
        let appeared = avatar.is_some() && avatar != self.avatar;
        let descended = self.ascended && !ascended;
        self.avatar = avatar;
        self.ascended = ascended;
        if appeared {
            let trip = find_avatar(world, me)?;
            let place = world
                .body(trip.at.body)
                .map_or_else(|| "the ascended world".to_owned(), |b| b.name.clone());
            return Some(Trip {
                caption: Some(format!("Ascending to {place}, at the galactic centre")),
                ..trip
            });
        }
        if descended && playing(world, me) {
            return new_home(world, me);
        }
        None
    }
}

fn playing(world: &World, me: PlayerId) -> bool {
    world.player_status(me) == Some(PlayerStatus::Playing)
}

/// The journey to `me`'s avatar ("Find my avatar"): no caption, the avatar selected.
pub fn find_avatar(world: &World, me: PlayerId) -> Option<Trip> {
    let id = world.avatar(me)?;
    let entity = world.entity(id)?;
    Some(Trip {
        at: entity.pos,
        caption: None,
        select: Some(id),
    })
}

/// The journey to a descended player's new home: its capital, else its first city or other
/// entity, on the planet it stands on.
fn new_home(world: &World, me: PlayerId) -> Option<Trip> {
    let home = world
        .capital(me)
        .and_then(|id| world.entity(id))
        .or_else(|| world.entities().find(|e| e.owner == me))?;
    let place = world
        .body(home.pos.body)
        .map_or_else(|| "a new home".to_owned(), |b| b.name.clone());
    Some(Trip {
        at: home.pos,
        caption: Some(format!("Descending to {place}")),
        select: None,
    })
}

/// The avatar's beacon, the "Find my avatar" button and the caption of a journey under way, in
/// the HUD: `caption` is the last journey's, shown while `flying`.
pub fn fill_hud(
    world: &World,
    me: PlayerId,
    hud: &mut HudSnapshot,
    caption: Option<String>,
    flying: bool,
) {
    let avatar = world.avatar(me).and_then(|id| world.entity(id));
    hud.beacon = avatar.map(|e| HudBeacon {
        body: e.pos.body.0,
        face: e.pos.face,
        x: e.pos.x,
        y: e.pos.y,
        owner: u8::try_from(me.0).unwrap_or(u8::MAX),
    });
    hud.find_avatar = avatar.is_some();
    hud.journey_caption = caption.filter(|_| flying);
    // The arrival grace (task 252): a shield on every avatar still in it, the countdown for
    // the person's own.
    hud.shielded = world
        .avatars()
        .filter(|(_, id)| world.grace_ticks_left(*id) > 0)
        .filter_map(|(owner, id)| {
            let e = world.entity(id)?;
            Some(HudBeacon {
                body: e.pos.body.0,
                face: e.pos.face,
                x: e.pos.x,
                y: e.pos.y,
                owner: u8::try_from(owner.0).unwrap_or(u8::MAX),
            })
        })
        .collect();
    if let Some(left) = world
        .avatar(me)
        .map(|id| world.grace_ticks_left(id))
        .filter(|left| *left > 0)
    {
        hud.banner.push((protected_line(left), SHIELD));
    }
}

/// The colour of the grace countdown: the shield's pale cyan.
const SHIELD: [u8; 4] = [150, 225, 255, 255];

/// "Protected: m:ss" for `ticks` of grace left, in game time (20 ticks a second), rounded up so
/// that it never shows 0:00 while the grace lasts.
pub fn protected_line(ticks: u64) -> String {
    let seconds = ticks.div_ceil(20);
    format!("Protected: {}:{:02}", seconds / 60, seconds % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::selection::{OrderSink, PLAYER};

    #[test]
    fn the_avatar_appearing_starts_the_journey_once_and_a_load_starts_none() {
        let mut world = crate::ascension_view::tests::ascended_choosing();
        let me = PLAYER;
        let mut watch = JourneyWatch::new(&world, me);
        assert_eq!(watch.update(&world, me), None);
        // Without an avatar there is nothing to find and no beacon.
        let mut hud = HudSnapshot::default();
        fill_hud(&world, me, &mut hud, None, false);
        assert!(hud.beacon.is_none() && !hud.find_avatar);
        assert_eq!(find_avatar(&world, me), None);
        crate::script::take_good(&mut OrderSink::Lead(&mut world), me).unwrap();
        world.step();
        let avatar = world.avatar(me).expect("an avatar");
        let trip = watch.update(&world, me).expect("a journey");
        assert_eq!(trip.select, Some(avatar));
        assert_eq!(trip.at, world.entity(avatar).unwrap().pos);
        assert_eq!(Some(trip.at.body), world.empyrean());
        let caption = trip.caption.clone().unwrap();
        assert!(caption.starts_with("Ascending to ") && caption.ends_with("galactic centre"));
        assert_eq!(watch.update(&world, me), None, "only once");
        // A game loaded with the avatar standing starts no journey.
        let mut loaded = JourneyWatch::new(&world, me);
        assert_eq!(loaded.update(&world, me), None);
        // The HUD marks the avatar and offers the button; the caption shows only while flying.
        fill_hud(&world, me, &mut hud, trip.caption.clone(), true);
        let beacon = hud.beacon.expect("a beacon");
        assert_eq!(rom_sim::BodyId(beacon.body), trip.at.body);
        assert_eq!((beacon.x, beacon.y), (trip.at.x, trip.at.y));
        assert!(hud.find_avatar);
        assert_eq!(hud.journey_caption, trip.caption);
        fill_hud(&world, me, &mut hud, trip.caption.clone(), false);
        assert_eq!(hud.journey_caption, None);
        // Just arrived: the grace shield on it and the countdown in the banner (task 252).
        assert_eq!(hud.shielded.len(), 1);
        assert_eq!(hud.shielded[0], beacon);
        let left = world.grace_ticks_left(avatar);
        assert!(left > 0);
        assert!(hud.banner.iter().any(|(l, _)| *l == protected_line(left)));
        // "Find my avatar" goes to it without a caption and selects it.
        let found = find_avatar(&world, me).unwrap();
        assert_eq!((found.caption.clone(), found.select), (None, Some(avatar)));
        assert_eq!(found.request().body, trip.at.body.0);
    }

    #[test]
    fn the_grace_counts_down_in_minutes_and_seconds() {
        assert_eq!(protected_line(6000), "Protected: 5:00");
        assert_eq!(protected_line(5999), "Protected: 5:00");
        assert_eq!(protected_line(5980), "Protected: 4:59");
        assert_eq!(protected_line(1), "Protected: 0:01");
        assert_eq!(protected_line(20 * 75), "Protected: 1:15");
    }
}
