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
    RaylibHandle, RaylibMode3D, RaylibShader, RaylibTextureMode, RaylibThread, RenderTexture2D,
    WeakMaterial,
};

use crate::climate::{ClimateFrame, WinterLight};
use crate::cockpit::Cockpit;
use crate::globe::PlanetScene;
use crate::models::{BakedModel, ModelLook};
use crate::projectiles::{ProjectileGeometry, ShotFlight};
use crate::terrain::TileKind;
use crate::world_data::{
    BiomeSample, BodyInView, ControlledUnit, Season, TerrainInfo, Wind, WorldInfo,
};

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

/// A texture of the extension bound to a sampler of a program it replaced
/// ([`RenderExtension::samplers`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SamplerTexture {
    /// The `uniform sampler2D` of the replaced program.
    pub sampler: String,
    /// The OpenGL id of a 2D texture the extension made and keeps alive while the render thread
    /// runs (`Texture2D::id`).
    pub texture: u32,
}

/// The first texture unit given to the extension's textures: raylib's material maps use the
/// units below it, and the game's own samplers lower ones still.
pub const EXTENSION_FIRST_UNIT: i32 = 12;
/// How many distinct textures the extension may bind, across every program: units
/// [`EXTENSION_FIRST_UNIT`] to 15, the least every OpenGL 3.3 driver offers.
pub const EXTENSION_UNITS: usize = 4;

/// The texture units handed to the extension's textures on this thread, one per texture.
#[derive(Debug, Default)]
pub(crate) struct SamplerUnits {
    textures: Vec<u32>,
}

impl SamplerUnits {
    /// The unit of `texture`: the one it already has, else the next free one; `None` once
    /// [`EXTENSION_UNITS`] textures hold every unit.
    pub(crate) fn unit_for(&mut self, texture: u32) -> Option<i32> {
        let index = match self.textures.iter().position(|t| *t == texture) {
            Some(index) => index,
            None if self.textures.len() < EXTENSION_UNITS => {
                self.textures.push(texture);
                self.textures.len() - 1
            }
            None => return None,
        };
        Some(EXTENSION_FIRST_UNIT + index as i32)
    }

    /// Each texture with its unit.
    pub(crate) fn bound(&self) -> impl Iterator<Item = (i32, u32)> + '_ {
        (EXTENSION_FIRST_UNIT..).zip(self.textures.iter().copied())
    }
}

thread_local! {
    /// The render thread's extension texture units (the thread owns every GL object).
    static UNITS: std::cell::RefCell<SamplerUnits> = std::cell::RefCell::new(SamplerUnits::default());
}

/// Binds the extension's textures to their units for the frame that follows (task 207). Nothing
/// happens without any: the community edition makes no GL call here.
pub(crate) fn bind_extension_textures() {
    UNITS.with(|units| {
        for (unit, texture) in units.borrow().bound() {
            // SAFETY: on the render thread with its GL context current; units from
            // EXTENSION_FIRST_UNIT up are used by nothing else, and the active unit is restored.
            unsafe {
                raylib::ffi::rlActiveTextureSlot(unit);
                raylib::ffi::rlEnableTexture(texture);
                raylib::ffi::rlActiveTextureSlot(0);
            }
        }
    });
}

/// What a frame is drawn with: given to the atmosphere, body and post-process hooks.
#[derive(Clone, Debug, PartialEq)]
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
    /// The match's seed: the same for every player of the match (task 207).
    pub seed: u64,
    /// The match's terrains as the rules define them, to resolve [`GroundInView::kind`] and the
    /// [`BiomeSample`]'s cells ([`FrameContext::ground_terrain`]).
    pub world: Arc<WorldInfo>,
    /// A coarse sample of the ground around the point looked at, on a planet.
    pub biome: Option<BiomeSample>,
    /// Whether the planet drawn has air (its body kind says so; a planet without a universe
    /// has); false when no planet is drawn.
    pub air: bool,
    /// The wind of the match at `render_tick`.
    pub wind: Wind,
    /// The season at `render_tick`, for the hemisphere of the point looked at.
    pub season: Season,
    /// The unit under direct control (task 200), while there is one.
    pub controlled: Option<ControlledUnit>,
    /// The climate of the planet drawn (task 222), once it is baked: its fields, the moment
    /// shown and the textures the game draws it from.
    pub climate: Option<ClimateFrame>,
}

impl FrameContext {
    /// The terrain of the ground at the point looked at, as the rules define it.
    pub fn ground_terrain(&self) -> Option<&TerrainInfo> {
        self.world.terrain_of(self.ground?.kind)
    }

    /// A frame of the match described by `world`: no planet, the camera at its defaults.
    pub fn of_world(world: Arc<WorldInfo>) -> Self {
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
            seed: world.seed,
            world,
            biome: None,
            air: false,
            wind: Wind::default(),
            season: Season::default(),
            controlled: None,
            climate: None,
        }
    }
}

impl Default for FrameContext {
    fn default() -> Self {
        Self::of_world(Arc::default())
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
/// simulation, or allocate without bound each frame. Every default leaves the picture as the
/// community edition draws it.
pub trait RenderExtension {
    /// Once for each shader program the renderer loads, when it loads it: the program's name
    /// (`app/docs/hd-seams.md` lists them) and its own sources. `Some` loads the returned
    /// sources instead; the game still sets the uniforms it sets on its own program.
    fn shader(&mut self, name: &str, vertex: &str, fragment: &str) -> Option<ShaderSource> {
        let _ = (name, vertex, fragment);
        None
    }

    /// Once for each program the extension replaced through [`RenderExtension::shader`], right
    /// after it is compiled: textures of the extension to bind to samplers of the program
    /// (task 207), for example a cloud texture for cheap cloud shadows. Each texture gets a unit
    /// of its own (at most [`EXTENSION_UNITS`] across every program), the sampler is pointed at
    /// it, and the texture is bound there for every frame.
    fn samplers(&mut self, name: &str) -> Vec<SamplerTexture> {
        let _ = name;
        Vec::new()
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

    /// For each body drawn as a sphere in the star-system view (planets, moons, rocks; not the
    /// star), after it and the atmosphere halos are drawn, and for the loaded planet once its own
    /// globe is drawn (`body.globe`, after the `AfterWorld` atmosphere): a cloud layer seen from
    /// space (task 207). `world` is the pass the body was drawn in.
    fn body_in_space(
        &mut self,
        world: &mut WorldPass<'_, '_, '_>,
        body: &BodyInView,
        frame: &FrameContext,
    ) {
        let _ = (world, body, frame);
    }

    /// Each time the render thread takes up a planet's surface: when a planet is published
    /// (`body` is its universe body id, or 0 on a map without a universe, such as a flat test
    /// map or a headless scene) and again, with the new scene, after each repaint of it (task
    /// 77's painted planets; same `body`). `scene` is the loaded planet: `n`, `kinds`,
    /// `heights` and `sea_level`; [`crate::Globe::new`] builds the geometry from it. It runs on
    /// the render thread before the planet's first frame, so return quickly and do heavy work
    /// (a climate bake, say) elsewhere, keeping the `Arc`. The default does nothing.
    fn planet_surface(&mut self, body: u32, scene: &Arc<PlanetScene>) {
        let _ = (body, scene);
    }

    /// Each time a climate is baked (task 222): for the loaded planet from its surface (again
    /// after a repaint), for another habitable body as a uniform planet until its surface is
    /// seen. `baked` holds every fixed field ([`rom_climate::Baked::static_texels`]) and
    /// evaluates the climate and the weather anywhere ([`rom_climate::Baked::climate`],
    /// [`rom_climate::Baked::sky`]); keep the `Arc` to draw an edition's effects from the same
    /// climate. The default does nothing.
    fn climate_baked(&mut self, body: u32, baked: &Arc<rom_climate::Baked>) {
        let _ = (body, baked);
    }

    /// Before the game draws a body's cloud layer (task 222): on a planet each frame for the
    /// loaded planet (`body.globe`), after `body_in_space`; in the star-system view for each
    /// habitable body with air. Return `true` when the extension drew its own layer for it in
    /// place of the game's; the default returns `false` and the game draws its own.
    fn cloud_layer(
        &mut self,
        world: &mut WorldPass<'_, '_, '_>,
        body: &BodyInView,
        frame: &FrameContext,
    ) -> bool {
        let _ = (world, body, frame);
        false
    }

    /// Each frame with a stellarator at work in view (task 235), inside the world pass before
    /// the overlays: each ring's frame, how far it has dialed, whether it receives, how long its
    /// link has been open and has left, and its clear opening. Return `true` when the extension
    /// drew the lit coil and the lens itself in place of the game's; the default returns
    /// `false`.
    fn stellarators(
        &mut self,
        world: &mut WorldPass<'_, '_, '_>,
        rings: &[crate::StellaratorInView],
        frame: &FrameContext,
    ) -> bool {
        let _ = (world, rings, frame);
        false
    }

    /// Each frame of a planet with winter lights in view (task 222), inside the world pass
    /// after the overlays: every light's place, colour, phase and winter strength. Return
    /// `true` when the extension drew them itself (a glowing version) in place of the game's
    /// points; the default returns `false`.
    fn winter_lights(
        &mut self,
        world: &mut WorldPass<'_, '_, '_>,
        lights: &[WinterLight],
        frame: &FrameContext,
    ) -> bool {
        let _ = (world, lights, frame);
        false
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

    /// Each frame in the pilot's view of an aircraft or a spaceship under direct control (task
    /// 211; `frame.controlled` says `pilot`), after [`RenderExtension::post_process`] and before
    /// the HUD: the cockpit frame over `image`, around `cockpit.area`. The default draws the
    /// community edition's plain frame ([`crate::draw_cockpit`]); an edition draws its own
    /// cockpit in its place (or calls the default and draws over it).
    fn cockpit(
        &mut self,
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        image: &mut RenderTexture2D,
        cockpit: &Cockpit,
        frame: &FrameContext,
    ) {
        let _ = frame;
        crate::cockpit::draw_cockpit(rl, thread, image, cockpit);
    }
}

/// Tells the extension which planet scene the render thread took up.
pub(crate) fn offer_planet_surface(
    ext: &mut dyn RenderExtension,
    body: u32,
    scene: &Arc<PlanetScene>,
) {
    ext.planet_surface(body, scene);
}

/// The extension's sources for the program `name` and its samplers' units, or `None` to keep the
/// game's program: the part of [`load_shader`] that needs no GL.
pub(crate) fn plan_program(
    ext: &mut dyn RenderExtension,
    units: &mut SamplerUnits,
    name: &str,
    vertex: &str,
    fragment: &str,
) -> Option<(ShaderSource, Vec<(String, i32)>)> {
    let source = ext.shader(name, vertex, fragment)?;
    let mut bound = Vec::new();
    for SamplerTexture { sampler, texture } in ext.samplers(name) {
        match units.unit_for(texture) {
            Some(unit) => bound.push((sampler, unit)),
            None => eprintln!(
                "rom-render: program {name}: no texture unit left for sampler {sampler} (at most {EXTENSION_UNITS} textures)"
            ),
        }
    }
    Some((source, bound))
}

/// Loads the shader program `name` from `vertex` and `fragment`, or from the sources the
/// extension gives in their place, with its textures bound to the program's samplers.
pub(crate) fn load_shader(
    rl: &mut RaylibHandle,
    thread: &RaylibThread,
    ext: &mut dyn RenderExtension,
    name: &str,
    vertex: &str,
    fragment: &str,
) -> raylib::prelude::Shader {
    let planned =
        UNITS.with(|units| plan_program(ext, &mut units.borrow_mut(), name, vertex, fragment));
    match planned {
        Some((source, bound)) => {
            let mut shader =
                rl.load_shader_from_memory(thread, Some(&source.vertex), Some(&source.fragment));
            for (sampler, unit) in &bound {
                let location = shader.get_shader_location(sampler);
                if location < 0 {
                    eprintln!("rom-render: program {name} has no sampler {sampler}");
                    continue;
                }
                shader.set_shader_value(location, *unit);
            }
            if !bound.is_empty() {
                bind_extension_textures();
            }
            shader
        }
        None => rl.load_shader_from_memory(thread, Some(vertex), Some(fragment)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A test extension: replaces the terrain and sea programs and binds its textures to them.
    struct Clouds;

    impl RenderExtension for Clouds {
        fn shader(&mut self, name: &str, vertex: &str, fragment: &str) -> Option<ShaderSource> {
            matches!(name, "terrain" | "sea" | "sky").then(|| ShaderSource {
                vertex: vertex.to_owned(),
                fragment: format!("uniform sampler2D cloudMap;\n{fragment}"),
            })
        }

        fn samplers(&mut self, name: &str) -> Vec<SamplerTexture> {
            let bind = |sampler: &str, texture| SamplerTexture {
                sampler: sampler.into(),
                texture,
            };
            match name {
                "terrain" => vec![bind("cloudMap", 77), bind("weatherMap", 78)],
                "sea" => vec![bind("cloudMap", 77)],
                "sky" => vec![bind("a", 79), bind("b", 80), bind("c", 81)],
                // Never asked: the program is not replaced.
                _ => vec![bind("cloudMap", 99)],
            }
        }
    }

    /// Records the planet scenes it is handed.
    #[derive(Default)]
    struct Surfaces(Vec<(u32, u32, Option<u8>)>);

    impl RenderExtension for Surfaces {
        fn planet_surface(&mut self, body: u32, scene: &Arc<PlanetScene>) {
            self.0.push((body, scene.n, scene.sea_level));
        }
    }

    fn scene_of(sea_level: Option<u8>) -> Arc<PlanetScene> {
        Arc::new(PlanetScene {
            n: 1,
            kinds: Vec::new(),
            heights: Vec::new(),
            feature_colors: Default::default(),
            starts: Vec::new(),
            nodes: Vec::new(),
            sun: Default::default(),
            sea_level,
        })
    }

    #[test]
    fn the_extension_sees_a_published_planet_and_its_repaint() {
        let mut ext = Surfaces::default();
        offer_planet_surface(&mut ext, 7, &scene_of(None));
        offer_planet_surface(&mut ext, 7, &scene_of(Some(90)));
        assert_eq!(ext.0, vec![(7, 1, None), (7, 1, Some(90))]);
        // The community edition ignores it.
        offer_planet_surface(&mut Community, 7, &scene_of(None));
    }

    #[test]
    fn a_test_extension_binds_a_texture_to_a_replaced_program() {
        let mut units = SamplerUnits::default();
        let mut ext = Clouds;
        let (source, bound) =
            plan_program(&mut ext, &mut units, "terrain", "vs", "fs").expect("replaced");
        assert!(source.fragment.contains("cloudMap"));
        assert_eq!(
            bound,
            vec![("cloudMap".to_owned(), 12), ("weatherMap".to_owned(), 13)]
        );
        // The same texture keeps its unit in another program.
        let (_, sea) = plan_program(&mut ext, &mut units, "sea", "vs", "fs").expect("replaced");
        assert_eq!(sea, vec![("cloudMap".to_owned(), 12)]);
        // A program the extension keeps binds nothing.
        assert_eq!(plan_program(&mut ext, &mut units, "box", "vs", "fs"), None);
        assert_eq!(
            plan_program(&mut Community, &mut units, "terrain", "vs", "fs"),
            None
        );
        // Four units in all: the fifth texture finds none.
        let (_, sky) = plan_program(&mut ext, &mut units, "sky", "vs", "fs").expect("replaced");
        assert_eq!(sky, vec![("a".to_owned(), 14), ("b".to_owned(), 15)]);
        assert_eq!(
            units.bound().collect::<Vec<_>>(),
            vec![(12, 77), (13, 78), (14, 79), (15, 80)]
        );
    }

    #[test]
    fn the_frame_resolves_the_ground_to_its_terrain() {
        use crate::world_data::{BaseTerrainIds, TerrainInfo};
        let world = Arc::new(WorldInfo {
            seed: 9,
            terrains: vec![TerrainInfo {
                id: 3,
                key: "ter.plain".into(),
                layer: "ground".into(),
                tags: vec![],
            }],
            base: BaseTerrainIds {
                land: Some(3),
                ..BaseTerrainIds::default()
            },
        });
        let mut frame = FrameContext::of_world(world);
        assert_eq!(frame.seed, 9);
        assert_eq!(frame.ground_terrain(), None);
        frame.ground = Some(GroundInView {
            kind: TileKind::Land,
            height: 0.0,
            altitude: 3.0,
        });
        assert_eq!(
            frame.ground_terrain().map(|t| t.key.as_str()),
            Some("ter.plain")
        );
        let default = FrameContext::default();
        assert_eq!(
            (default.seed, default.air, default.controlled),
            (0, false, None)
        );
    }
}
