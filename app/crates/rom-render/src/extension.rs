// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The render extension (task 199): how another program built on these crates changes the look
//! of the world without a copy of the renderer. `app/docs/hd-seams.md` describes it for its
//! users.
//!
//! The render thread makes one [`RenderExtension`] through the [`ExtensionFactory`] the program
//! passes to [`crate::RenderWorker::start_with`], with its GL context current, and keeps it until
//! the thread ends. Every hook has a default that leaves the picture exactly as the community
//! edition draws it; [`Community`] keeps every default. The hooks are presentation only: they
//! see copies of what is drawn, never the simulation.

use std::sync::Arc;

use raylib::prelude::{
    RaylibHandle, RaylibMode3D, RaylibTextureMode, RaylibThread, RenderTexture2D, WeakMaterial,
};

use crate::models::{BakedModel, ModelLook};
use crate::projectiles::{ProjectileGeometry, ShotFlight};
use crate::terrain::TileKind;

/// The world's 3D pass, drawing into the frame's render target with the camera of the frame and
/// the world's depth buffer: what a hook draws here is hidden behind the ground and the models.
pub type WorldPass<'a, 'b, 'c> = RaylibMode3D<'a, RaylibTextureMode<'b, 'c, RaylibHandle>>;

/// Makes the extension on the render thread, once, with raylib's GL context current: the place
/// to load the extension's own shaders, textures and meshes.
pub type ExtensionFactory =
    Arc<dyn Fn(&mut RaylibHandle, &RaylibThread) -> Box<dyn RenderExtension> + Send + Sync>;

/// The factory of the community edition: [`Community`], every hook at its default.
pub fn community() -> ExtensionFactory {
    Arc::new(|_, _| Box::new(Community))
}

/// The community edition's extension: draws exactly what the renderer draws on its own.
#[derive(Clone, Copy, Debug, Default)]
pub struct Community;

impl RenderExtension for Community {}

/// A replacement for one of the game's shader programs (GLSL 330, as raylib loads them).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShaderSource {
    /// The vertex stage.
    pub vertex: String,
    /// The fragment stage.
    pub fragment: String,
}

/// What replaces one composed model of the game ([`RenderExtension::model`]).
#[derive(Clone, Debug, Default)]
pub struct ModelOverride {
    /// Geometry in the part kit's vertex layout (near and far versions and their rig), drawn in
    /// place of the baked parts; `None` keeps the game's geometry.
    pub baked: Option<BakedModel>,
    /// A material to draw the model with instead of the game's model material; `None` keeps the
    /// game's. The extension owns it and must keep it alive while the render thread runs.
    pub material: Option<WeakMaterial>,
}

/// When [`RenderExtension::atmosphere`] is called within the world's 3D pass of a planet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Atmosphere {
    /// After the sky and before the ground: the depth buffer is empty.
    BeforeWorld,
    /// After everything of the world (ground, sea, objects, models, projectiles), before the
    /// health bars, names and HUD: the depth buffer holds the world.
    AfterWorld,
}

/// The ground at the point the camera looks at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroundInView {
    /// Its tile kind: land, sea, or a feature terrain whose id is the terrain's definition id
    /// in the rules (`rom_rules::DefId`).
    pub kind: TileKind,
    /// Height of the ground (or of the sea surface) above sea level, tiles.
    pub height: f32,
    /// Height of the eye above that ground, tiles.
    pub altitude: f32,
}

/// What a frame is drawn with: given to the atmosphere and post-process hooks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameContext {
    /// Whether a planet's world pass drew this frame (else space, a flat map or a review).
    pub planet: bool,
    /// The camera: eye, point looked at and up, in the frame of the world drawn (on a planet:
    /// tiles, the planet's centre at the origin).
    pub eye: [f32; 3],
    /// See `eye`.
    pub target: [f32; 3],
    /// See `eye`.
    pub up: [f32; 3],
    /// Vertical field of view, degrees.
    pub fovy: f32,
    /// Size of the render target, pixels.
    pub size: (u32, u32),
    /// Radius of the planet at sea level, tiles; 0 without a planet.
    pub planet_radius: f32,
    /// Unit vector from the planet toward the light that represents the sun.
    pub toward_sun: [f32; 3],
    /// Seconds of the render clock that moves wind, waves and the models' motion (wraps at one
    /// hour).
    pub time: f32,
    /// The simulation time drawn, in ticks (20 a game second), between two snapshots.
    pub render_tick: f64,
    /// The newest simulation tick received.
    pub tick: u64,
    /// The ground at the point looked at, on a planet.
    pub ground: Option<GroundInView>,
}

impl Default for FrameContext {
    fn default() -> Self {
        Self {
            planet: false,
            eye: [0.0, 0.0, 1.0],
            target: [0.0; 3],
            up: [0.0, 1.0, 0.0],
            fovy: 45.0,
            size: (0, 0),
            planet_radius: 0.0,
            toward_sun: [0.0, 1.0, 0.0],
            time: 0.0,
            render_tick: 0.0,
            tick: 0,
            ground: None,
        }
    }
}

/// The projectiles of one frame on a planet: what [`RenderExtension::shots`] is given.
pub struct Shots<'a> {
    pub(crate) flights: &'a crate::projectiles::Projectiles,
    pub(crate) now: f64,
    pub(crate) frame: &'a FrameContext,
}

impl Shots<'_> {
    /// The render tick the flights are drawn at.
    pub fn now(&self) -> f64 {
        self.now
    }

    /// The frame being drawn.
    pub fn frame(&self) -> &FrameContext {
        self.frame
    }

    /// Every projectile kept, in flight or landing, as drawn at [`Shots::now`]; drone grids are
    /// not flights (they are drawn with the geometry).
    pub fn flights(&self) -> impl Iterator<Item = ShotFlight> + '_ {
        self.flights.flights(self.now)
    }
}

/// The hooks of a render extension. Each runs on the render thread; none may block, touch the
/// simulation, or allocate without bound each frame. Every default leaves the picture as it is.
pub trait RenderExtension {
    /// Once for each shader program the renderer loads, when it loads it: the program's name
    /// (`app/docs/hd-seams.md` lists them) and its own sources. `Some` loads the returned
    /// sources instead; the game still sets the uniforms it sets on its own program.
    fn shader(&mut self, name: &str, vertex: &str, fragment: &str) -> Option<ShaderSource> {
        let _ = (name, vertex, fragment);
        None
    }

    /// Once for each composed model when the models of a planet or map are uploaded: its look
    /// (`id` is `<entity key>@<age>`, or for the renderer's own `projectile.<kind>`,
    /// `kit.lift_engine` and the drop pod's `kit.drop_pod…`). `Some` replaces its geometry, its
    /// material, or both.
    fn model(&mut self, look: &ModelLook) -> Option<ModelOverride> {
        let _ = look;
        None
    }

    /// Each frame of a planet, inside the world pass, just before the game draws its
    /// projectiles: the flights and the geometry the game is about to draw (streaks, beams and
    /// glows, smoke, lines, models). Change the geometry to change what the game draws (clear
    /// it to draw them all yourself) and draw into `world` what the game does not draw.
    fn shots(
        &mut self,
        world: &mut WorldPass<'_, '_, '_>,
        shots: &Shots<'_>,
        geometry: &mut ProjectileGeometry,
    ) {
        let _ = (world, shots, geometry);
    }

    /// Each frame of a planet, inside the world pass, before and after the world is drawn: fog,
    /// weather, clouds.
    fn atmosphere(
        &mut self,
        stage: Atmosphere,
        world: &mut WorldPass<'_, '_, '_>,
        frame: &FrameContext,
    ) {
        let _ = (stage, world, frame);
    }

    /// Each frame, once the world is drawn into `image` and before the HUD is drawn over it:
    /// change the picture (draw it through a shader into a target of your own and back).
    fn post_process(
        &mut self,
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        image: &mut RenderTexture2D,
        frame: &FrameContext,
    ) {
        let _ = (rl, thread, image, frame);
    }
}

/// Loads the shader program `name` from `vertex` and `fragment`, or from the sources the
/// extension gives in their place.
pub(crate) fn load_shader(
    rl: &mut RaylibHandle,
    thread: &RaylibThread,
    ext: &mut dyn RenderExtension,
    name: &str,
    vertex: &str,
    fragment: &str,
) -> raylib::prelude::Shader {
    match ext.shader(name, vertex, fragment) {
        Some(source) => {
            rl.load_shader_from_memory(thread, Some(&source.vertex), Some(&source.fragment))
        }
        None => rl.load_shader_from_memory(thread, Some(vertex), Some(fragment)),
    }
}
