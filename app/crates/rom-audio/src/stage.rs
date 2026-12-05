// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! What an edition changes in the sound (task 199): recorded sounds in place of generated ones
//! ([`crate::SoundOverrides`]) and a stage of the mixer ([`MixStage`]), for example a reverb that
//! follows the surroundings. The community edition gives neither, and the sound is unchanged.

use std::sync::Arc;

use crate::decode::SoundOverrides;
use crate::table::Category;

/// Where the listener is, as the game hears it: given to [`MixStage::surroundings`] after each
/// snapshot the sound director looks at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Surroundings {
    /// The terrain at the point the camera looks at: its definition id in the rules
    /// (`rom_rules::DefId`); `None` in space or over unknown ground.
    pub terrain: Option<u32>,
    /// How much of the planet's surface is heard: 1 near the ground, 0 from far above it.
    pub surface: f32,
    /// Whether the camera is in space, away from any planet.
    pub in_space: bool,
    /// Daylight over the point looked at: 1 by day, 0 by night.
    pub daylight: f32,
    /// Buildings standing within [`BUILT_UP_REACH`] tiles of the point looked at (task 207);
    /// 0 in space.
    pub buildings: u32,
    /// How built-up that place is: the share of the ground within [`BUILT_UP_REACH`] tiles that
    /// buildings cover, 0 open land to 1 a packed city.
    pub built_up: f32,
}

/// The reach, in tiles about the point looked at, within which [`Surroundings::buildings`] and
/// [`Surroundings::built_up`] count.
pub const BUILT_UP_REACH: f32 = 6.0;

/// A stage of the mixer, run on the audio thread for every block it mixes: it may change the
/// sound of each category before the categories, the music and the master are summed. It must
/// not block or allocate; it is made once the output rate is known ([`StageFactory`]).
pub trait MixStage: Send {
    /// Changes one block of one category's sound: interleaved stereo at `rate` frames a second.
    /// `foreground` is the block of its voices and alerts, else the rest of the category (which
    /// is ducked under them).
    fn process(&mut self, category: Category, foreground: bool, block: &mut [f32], rate: u32);

    /// The listener's latest surroundings (often unchanged since the last call).
    fn surroundings(&mut self, surroundings: &Surroundings) {
        let _ = surroundings;
    }
}

/// Makes the edition's mixer stage on the audio thread for an output of `rate` frames a second.
pub type StageFactory = Arc<dyn Fn(u32) -> Box<dyn MixStage> + Send + Sync>;

/// What an edition changes in the sound; the default (the community edition) changes nothing.
#[derive(Clone, Default)]
pub struct EditionSound {
    /// Recorded sounds in place of generated ones.
    pub overrides: SoundOverrides,
    /// The mixer stage; `None` passes the sound through unchanged.
    pub stage: Option<StageFactory>,
}

impl std::fmt::Debug for EditionSound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EditionSound")
            .field("overrides", &self.overrides.len())
            .field("stage", &self.stage.is_some())
            .finish()
    }
}
