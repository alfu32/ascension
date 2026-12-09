// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The GPU side of the material library: the land, water and object shaders built from the
//! files in `assets/shaders`, their per-planet and per-frame uniforms, and the baked feature
//! objects (uploaded once, then drawn instanced from the chunks in view).

use std::collections::BTreeMap;

use super::*;
use crate::features::{BakedFeatures, FeatureChunk};
use crate::looks::{DETAIL_FRAGMENT_FAR, DETAIL_FRAGMENT_NEAR, MaterialLook, Program, SceneLooks};
use crate::materials::{MAX_SLOTS, SurfaceSlots};
use crate::terrain::TileKind;

const NOISE: &str = include_str!("../../../../assets/shaders/noise.glsl");
const MATERIALS: &str = include_str!("../../../../assets/shaders/materials.glsl");
pub(super) const TERRAIN_VS: &str = include_str!("../../../../assets/shaders/terrain.vs");
const TERRAIN_FS: &str = include_str!("../../../../assets/shaders/terrain.fs");
pub(super) const WATER_VS: &str = include_str!("../../../../assets/shaders/water.vs");
const WATER_FS: &str = include_str!("../../../../assets/shaders/water.fs");
const OBJECT_VS: &str = include_str!("../../../../assets/shaders/object.vs");
const OBJECT_FS: &str = include_str!("../../../../assets/shaders/object.fs");

/// Farthest distance from the eye, in tiles, at which feature objects are drawn.
const OBJECT_DRAW_DISTANCE: f32 = 130.0;
/// Distance from the eye, in tiles, beyond which objects cast no shadow.
const OBJECT_SHADOW_DISTANCE: f32 = 70.0;
/// Distance from the eye, in tiles, beyond which objects use their coarse meshes.
const OBJECT_NEAR_DISTANCE: f32 = 36.0;
/// Distance from the eye, in tiles, within which trees use their close meshes (task 204).
const OBJECT_CLOSE_DISTANCE: f32 = 12.0;
/// Distance, in tiles, beyond [`OBJECT_CLOSE_DISTANCE`] over which trees blend from their close
/// meshes to their near meshes.
const OBJECT_CLOSE_BLEND: f32 = 5.0;
/// Steps of the blend: shares are multiples of its inverse, so the two fades of an instance
/// split the screen-door pattern exactly.
const BLEND_STEPS: f32 = 256.0;

/// Which meshes draw an instance at some distance from the eye.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Lod {
    /// The close mesh alone.
    Close,
    /// The close and the near mesh, each on its part of a screen-door pattern; the close
    /// mesh's share of the pixels.
    Blend(f32),
    /// The near mesh.
    Near,
}

/// The meshes of an instance `distance_sq` (squared tiles) from the eye, within the near
/// distance, whose object has a close mesh when `close` is set.
fn lod_at(distance_sq: f32, close: bool) -> Lod {
    let blend_end = OBJECT_CLOSE_DISTANCE + OBJECT_CLOSE_BLEND;
    if !close || distance_sq >= blend_end * blend_end {
        return Lod::Near;
    }
    if distance_sq < OBJECT_CLOSE_DISTANCE * OBJECT_CLOSE_DISTANCE {
        return Lod::Close;
    }
    let t = (blend_end - distance_sq.sqrt()) / OBJECT_CLOSE_BLEND;
    match (t.clamp(0.0, 1.0) * BLEND_STEPS).round() / BLEND_STEPS {
        share if share >= 1.0 => Lod::Close,
        share if share <= 0.0 => Lod::Near,
        share => Lod::Blend(share),
    }
}

/// Distance from a tree's axis, in tiles, within which an eye below its top may cut it open
/// (task 231).
const EYE_AMONG_RADIUS: f32 = 2.5;
/// Radius, in tiles, of the sphere round the eye in which the trees the eye is among draw no
/// leaves: the camera passes through a forest's canopy near the street view, and sees past the
/// leaves right at the lens instead of a wall of green; trunks stay whole. A clean cut, not a
/// screen door, so nothing looks grainy.
const EYE_CUT_RADIUS: f32 = 1.6;

/// The fade (m15) of an instance whose leaves within `radius` (above 0.5) tiles of the eye are
/// cut away; the object shader reads a fade above 1.5 as 1 + that radius and keeps every
/// other fragment.
fn fade_cut(radius: f32) -> f32 {
    1.0 + radius
}

/// Whether `eye` is among the trees an instance `transform` places, whose mesh reaches `top`:
/// between their foot and top, and within [`EYE_AMONG_RADIUS`] of their axis.
fn eye_among(transform: &Matrix, top: f32, eye: [f32; 3]) -> bool {
    let up = [transform.m4, transform.m5, transform.m6];
    let length_sq = up[0] * up[0] + up[1] * up[1] + up[2] * up[2];
    if length_sq <= 0.0 {
        return false;
    }
    let v = [
        eye[0] - transform.m12,
        eye[1] - transform.m13,
        eye[2] - transform.m14,
    ];
    let dot = v[0] * up[0] + v[1] * up[1] + v[2] * up[2];
    // The eye's height in the mesh, and its distance from the axis in the world.
    let local = dot / length_sq;
    let lateral_sq = v[0] * v[0] + v[1] * v[1] + v[2] * v[2] - dot * dot / length_sq;
    (0.0..top).contains(&local) && lateral_sq < EYE_AMONG_RADIUS * EYE_AMONG_RADIUS
}

/// The instance cell (m15) the object shader reads as the fade of the close mesh of a blended
/// instance: it keeps the pixels whose pattern value is below `share`.
fn fade_close(share: f32) -> f32 {
    share
}

/// The fade of the near mesh of a blended instance: it keeps the pixels the close mesh leaves.
fn fade_near(share: f32) -> f32 {
    -1.0 - share
}

/// Texture unit the noise texture is bound to while the world is drawn.
pub(super) const NOISE_SLOT: i32 = 2;
/// Side of the noise texture in texels; the shaders assume it.
const NOISE_SIZE: usize = 256;

/// The noise texture's texels (RGBA): a random red value per texel, and in green the red value
/// of the texel 37 to the right and 17 down (wrapping), as `noise.glsl` expects.
pub(super) fn noise_pixels() -> Vec<u8> {
    let red = |x: usize, y: usize| {
        let mut rng = crate::features::Rng::new(0x006e_6f69_7365, (y * NOISE_SIZE + x) as u64);
        (rng.unit() * 256.0).min(255.0) as u8
    };
    let mut out = Vec::with_capacity(NOISE_SIZE * NOISE_SIZE * 4);
    for y in 0..NOISE_SIZE {
        for x in 0..NOISE_SIZE {
            let shifted = red((x + 37) % NOISE_SIZE, (y + 17) % NOISE_SIZE);
            out.extend_from_slice(&[red(x, y), shifted, 0, 255]);
        }
    }
    out
}

/// Uploads the noise texture, filtered and repeating.
pub(super) fn load_noise(thread: &RaylibThread) -> Option<raylib::prelude::Texture2D> {
    use raylib::prelude::RaylibTexture2D;
    let mut pixels = noise_pixels();
    let image = raylib::ffi::Image {
        data: pixels.as_mut_ptr().cast(),
        width: NOISE_SIZE as i32,
        height: NOISE_SIZE as i32,
        mipmaps: 1,
        format: raylib::consts::PixelFormat::PIXELFORMAT_UNCOMPRESSED_R8G8B8A8 as i32,
    };
    // SAFETY: render thread with an active GL context; `image` points at `pixels`, which holds
    // exactly width × height RGBA texels and outlives the call, and raylib only reads it. The
    // texture it returns is owned by the wrapper, which unloads it on drop.
    let texture =
        unsafe { raylib::prelude::Texture2D::from_raw(raylib::ffi::LoadTextureFromImage(image)) };
    if texture.id == 0 {
        eprintln!("rom-render: could not upload the noise texture");
        return None;
    }
    texture.set_texture_filter(
        thread,
        raylib::consts::TextureFilter::TEXTURE_FILTER_BILINEAR,
    );
    texture.set_texture_wrap(thread, raylib::consts::TextureWrap::TEXTURE_WRAP_REPEAT);
    Some(texture)
}

/// Binds the noise texture to its unit for the draws that follow, or unbinds it.
pub(super) fn bind_noise(texture: Option<u32>) {
    // SAFETY: the render thread has an active GL context; this only changes the texture bound to
    // a unit that raylib's default materials leave unused.
    unsafe {
        raylib::ffi::rlActiveTextureSlot(NOISE_SLOT);
        match texture {
            Some(id) => raylib::ffi::rlEnableTexture(id),
            None => raylib::ffi::rlDisableTexture(),
        }
        raylib::ffi::rlActiveTextureSlot(0);
    }
}

/// Points a material shader's noise sampler at [`NOISE_SLOT`].
pub(super) fn set_noise_slot(shader: &mut Shader) {
    let location = shader.get_shader_location("noiseTexture");
    shader.set_shader_value(location, NOISE_SLOT);
}

/// Fills the insertion points of a shader template.
pub(super) fn expand(template: &str) -> String {
    template
        .replace("/*LIGHTING*/", &sun::glsl_lighting())
        .replace("/*NOISE*/", NOISE)
        .replace("/*MATERIALS*/", MATERIALS)
}

/// Marks the end of the noise helpers a vertex shader may use: what follows needs screen
/// derivatives, which only fragment shaders have.
const NOISE_FRAGMENT_ONLY: &str = "// Derivative bump mapping";

/// Fills the insertion points of a vertex shader template: the noise helpers without the
/// derivative ones, and the material library.
pub(super) fn expand_vertex(template: &str) -> String {
    let noise = NOISE
        .split_once(NOISE_FRAGMENT_ONLY)
        .map_or(NOISE, |(before, _)| before);
    template
        .replace("/*NOISE*/", noise)
        .replace("/*MATERIALS*/", MATERIALS)
        .replace("/*CLIMATE*/", &climate_vertex())
}

/// The climate's reading for a vertex stage without the lighting (task 222): the lighting's
/// two uniforms it needs, then [`super::climate::glsl_climate`].
fn climate_vertex() -> String {
    format!(
        "uniform int planet;\nuniform vec3 toSun;\n{}",
        super::climate::glsl_climate()
    )
}

/// The land shader's fragment source.
pub(super) fn terrain_fs() -> String {
    expand(TERRAIN_FS)
}

/// The sea shader's fragment source.
pub(super) fn water_fs() -> String {
    expand(WATER_FS)
}

/// The shader of baked objects and crops.
pub(super) fn load_object_shader(
    rl: &mut RaylibHandle,
    thread: &RaylibThread,
    ext: &mut dyn RenderExtension,
) -> Shader {
    load_shader(
        rl,
        thread,
        ext,
        "object",
        &expand_vertex(OBJECT_VS),
        &expand(OBJECT_FS),
    )
}

/// The screen-door fade of the object shader, the one statement that may discard a fragment:
/// the material level of detail, then the instance's blend between its close and near meshes
/// (task 204; 1 = no blend), then the cut round the eye of a tree the eye is among (task 231).
const OBJECT_FADE: &str = "    float screen = hash13(vec3(floor(gl_FragCoord.xy), 3.0));
    if (screen > detail || (fragFade < 0.0 ? screen < -1.0 - fragFade : screen >= fragFade)
        || (fragFade > 1.5 && fragProgram == 7 && distance(fragWorld, viewPosition) < fragFade - 1.0)) discard;
";

/// Asks for the depth test before the fragment program where the driver offers it.
const EARLY_DEPTH_TEST: &str = "#ifdef GL_ARB_shader_image_load_store
#extension GL_ARB_shader_image_load_store : enable
layout(early_fragment_tests) in;
#endif
";

/// The object shader's fragment source for objects at full detail (task 108): nothing fades, so
/// the screen-door discard is left out, and with it the fragments hidden behind the ground and
/// the HUD are rejected before the material program runs. At full detail the fade never
/// discards (the hash stays below 1), so the picture is the same.
pub(super) fn object_fs_solid() -> String {
    let source = expand(OBJECT_FS).replacen(OBJECT_FADE, "", 1);
    match source.split_once('\n') {
        Some((version, rest)) => format!("{version}\n{EARLY_DEPTH_TEST}{rest}"),
        None => source,
    }
}

/// The object shader for objects at full detail ([`object_fs_solid`]).
pub(super) fn load_object_shader_solid(
    rl: &mut RaylibHandle,
    thread: &RaylibThread,
    ext: &mut dyn RenderExtension,
) -> Shader {
    load_shader(
        rl,
        thread,
        ext,
        "object_solid",
        &expand_vertex(OBJECT_VS),
        &object_fs_solid(),
    )
}

/// Uniform values of the land material slots, in slot order.
struct SlotValues {
    programs: [i32; MAX_SLOTS],
    colours: [[f32; 3]; MAX_SLOTS],
    alts: [[f32; 3]; MAX_SLOTS],
    scales: [f32; MAX_SLOTS],
}

/// Material colours as the shaders take them, with a neutral look for an empty slot.
fn slot_values(slots: &[MaterialLook]) -> SlotValues {
    let mut values = SlotValues {
        programs: [0; MAX_SLOTS],
        colours: [[0.5; 3]; MAX_SLOTS],
        alts: [[0.5; 3]; MAX_SLOTS],
        scales: [1.0; MAX_SLOTS],
    };
    for (i, look) in slots.iter().take(MAX_SLOTS).enumerate() {
        values.programs[i] = look.program.id();
        values.colours[i] = look.colour;
        values.alts[i] = look.colour_alt;
        values.scales[i] = look.scale.max(0.01);
    }
    values
}

/// Gives the land shader its material slots.
pub(super) fn set_slots(shader: &mut Shader, slots: &SurfaceSlots) {
    let values = slot_values(&slots.slots);
    let location = shader.get_shader_location("slotProgram");
    shader.set_shader_value_v(location, &values.programs);
    let location = shader.get_shader_location("slotColour");
    shader.set_shader_value_v(location, &values.colours);
    let location = shader.get_shader_location("slotAlt");
    shader.set_shader_value_v(location, &values.alts);
    let location = shader.get_shader_location("slotScale");
    shader.set_shader_value_v(location, &values.scales);
}

/// Gives the sea shader the shallow and deep water materials of `looks` (map-like blues when
/// none is given).
pub(super) fn set_water(shader: &mut Shader, looks: &SceneLooks) {
    let water = |kind: TileKind| {
        looks
            .tile(kind)
            .and_then(|l| l.surface)
            .filter(|m| m.program == Program::Water)
    };
    let shallow = water(TileKind::ShallowSea);
    let deep = water(TileKind::DeepSea).or(shallow);
    let pair = |m: Option<MaterialLook>, fallback: [f32; 3]| {
        m.map_or((fallback, fallback), |m| (m.colour, m.colour_alt))
    };
    let (shallow_colour, shallow_alt) = pair(shallow, [0.22, 0.62, 0.74]);
    let (deep_colour, deep_alt) = pair(deep, [0.03, 0.14, 0.38]);
    for (name, value) in [
        ("shallowColour", shallow_colour),
        ("shallowAlt", shallow_alt),
        ("deepColour", deep_colour),
        ("deepAlt", deep_alt),
    ] {
        let location = shader.get_shader_location(name);
        shader.set_shader_value(location, value);
    }
}

/// Per-frame uniforms of the material shaders: the eye, the level of detail and the clock.
pub(super) fn set_frame(shader: &mut Shader, eye: [f32; 3], detail: f32, time: f32) {
    let location = shader.get_shader_location("viewPosition");
    shader.set_shader_value(location, eye);
    let location = shader.get_shader_location("detail");
    shader.set_shader_value(location, detail);
    let location = shader.get_shader_location("detailRange");
    shader.set_shader_value(location, [DETAIL_FRAGMENT_NEAR, DETAIL_FRAGMENT_FAR]);
    let location = shader.get_shader_location("time");
    shader.set_shader_value(location, time);
}

/// One placed object on the GPU side.
struct Placed {
    mesh: u16,
    transform: Matrix,
    tint: f32,
    tile: u32,
    hidden: bool,
    /// A building stands on its tile (task 172: trees in a forest built over).
    built_over: bool,
}

/// The instances of one object chunk.
struct ChunkGpu {
    centre: [f32; 3],
    radius: f32,
    placed: Vec<Placed>,
}

/// Uploaded variant meshes, the placed instances and this frame's draw lists.
pub(super) struct FeatureGpu {
    meshes: Vec<Mesh>,
    /// Coarse versions of `meshes`, for distant instances and the shadow map.
    far_meshes: Vec<Mesh>,
    /// Detailed versions of `meshes`, for trees close to the eye.
    close_meshes: Vec<Option<Mesh>>,
    /// Height of the top of each mesh in its own space, in tiles.
    tops: Vec<f32>,
    snow: Vec<Option<(f32, [f32; 3])>>,
    chunks: Vec<ChunkGpu>,
    pub(super) buildings: BTreeMap<u16, Vec<u16>>,
    /// Instances to draw this frame, per mesh: features in view, then crops.
    lists: Vec<Vec<Matrix>>,
    /// Distant instances to draw this frame with the coarse meshes.
    far_lists: Vec<Vec<Matrix>>,
    /// Close instances to draw this frame with the detailed meshes.
    close_lists: Vec<Vec<Matrix>>,
    /// Instances blending this frame, with their fade for the detailed meshes …
    blend_close: Vec<Vec<Matrix>>,
    /// … and for the near meshes.
    blend_near: Vec<Vec<Matrix>>,
    /// Crop instances of this frame, per mesh (they also cast shadows).
    pub(super) crops: Vec<Vec<Matrix>>,
    /// The buildings the instances were last hidden under: face, centre and footprint.
    built: Vec<(u8, i32, i32, u8, u8)>,
}

impl FeatureGpu {
    /// Uploads the meshes of `baked`; `None` when nothing was baked.
    pub(super) fn upload(thread: &RaylibThread, baked: &BakedFeatures) -> Option<Self> {
        if baked.meshes.is_empty() {
            return None;
        }
        let meshes: Vec<Mesh> = baked
            .meshes
            .iter()
            .filter_map(|m| upload(thread, m))
            .collect();
        let far_meshes: Vec<Mesh> = baked
            .far_meshes
            .iter()
            .filter_map(|m| upload(thread, m))
            .collect();
        if meshes.len() != baked.meshes.len() || far_meshes.len() != meshes.len() {
            return None;
        }
        // A close mesh that fails to upload leaves its trees at the near level.
        let mut close_meshes: Vec<Option<Mesh>> = baked
            .close_meshes
            .iter()
            .map(|m| m.as_ref().and_then(|m| upload(thread, m)))
            .collect();
        close_meshes.resize_with(meshes.len(), || None);
        let tops = baked
            .meshes
            .iter()
            .map(|m| m.positions.iter().fold(0.0f32, |top, p| top.max(p[1])))
            .collect();
        let chunks = baked.chunks.iter().map(chunk_gpu).collect();
        let empty = vec![Vec::new(); meshes.len()];
        Some(Self {
            lists: empty.clone(),
            far_lists: empty.clone(),
            close_lists: empty.clone(),
            blend_close: empty.clone(),
            blend_near: empty.clone(),
            crops: empty,
            meshes,
            far_meshes,
            close_meshes,
            tops,
            snow: baked.snow.clone(),
            chunks,
            buildings: baked.buildings.clone(),
            built: Vec::new(),
        })
    }

    /// Hides the instances standing on the tiles of buildings on the ground (task 172: a
    /// building in a forest stands over its trees, which stay forest underneath).
    pub(super) fn set_buildings(&mut self, globe: &Globe, views: &[crate::entities::EntityView]) {
        let key: Vec<(u8, i32, i32, u8, u8)> = views
            .iter()
            .filter(|v| v.building && v.altitude <= 0.0 && v.lift <= 0.0)
            .map(|v| {
                (
                    v.face,
                    (v.x * 1000.0).round() as i32,
                    (v.y * 1000.0).round() as i32,
                    v.footprint.0,
                    v.footprint.1,
                )
            })
            .collect();
        if key == self.built {
            return;
        }
        self.built = key;
        let mut tiles = std::collections::BTreeSet::new();
        crate::grass::block_buildings(globe, views, &mut tiles);
        for chunk in &mut self.chunks {
            for placed in &mut chunk.placed {
                placed.built_over = tiles.contains(&(placed.tile as usize));
            }
        }
    }

    /// Tints every instance by the shade of its tile (fog of war and borders).
    pub(super) fn apply_shades(&mut self, shades: &[[f32; 3]]) {
        for chunk in &mut self.chunks {
            for placed in &mut chunk.placed {
                let shade = shades
                    .get(placed.tile as usize)
                    .copied()
                    .unwrap_or([1.0; 3]);
                placed.transform.m3 = placed.tint * shade[0];
                placed.transform.m7 = placed.tint * shade[1];
                placed.transform.m11 = placed.tint * shade[2];
            }
        }
    }

    /// Hides baked instances on unknown terrain without rebuilding them.
    pub(super) fn conceal(&mut self, kinds: &[TileKind], hidden: &[TileKind]) {
        for chunk in &mut self.chunks {
            for placed in &mut chunk.placed {
                placed.hidden = hidden.contains(&kinds[placed.tile as usize]);
            }
        }
    }

    /// Fills the draw lists with the chunks `visible` accepts within reach of `eye`, then the
    /// crops of this frame.
    pub(super) fn prepare(&mut self, eye: [f32; 3], visible: &dyn Fn([f32; 3], f32) -> bool) {
        for list in self
            .lists
            .iter_mut()
            .chain(&mut self.far_lists)
            .chain(&mut self.close_lists)
            .chain(&mut self.blend_close)
            .chain(&mut self.blend_near)
        {
            list.clear();
        }
        for chunk in &self.chunks {
            let d = [0, 1, 2].map(|k| chunk.centre[k] - eye[k]);
            let distance = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            if distance - chunk.radius > OBJECT_DRAW_DISTANCE
                || !visible(chunk.centre, chunk.radius)
            {
                continue;
            }
            let near = distance - chunk.radius < OBJECT_NEAR_DISTANCE;
            for placed in chunk.placed.iter().filter(|p| !p.hidden && !p.built_over) {
                let e = placed.transform;
                let index = usize::from(placed.mesh);
                let distance_sq =
                    (e.m12 - eye[0]).powi(2) + (e.m13 - eye[1]).powi(2) + (e.m14 - eye[2]).powi(2);
                if !near || distance_sq >= OBJECT_NEAR_DISTANCE * OBJECT_NEAR_DISTANCE {
                    self.far_lists[index].push(e);
                    continue;
                }
                let close = self.close_meshes[index].is_some();
                // A tree the eye is among, within the close range, draws cut open round the eye.
                if close
                    && distance_sq < OBJECT_CLOSE_DISTANCE * OBJECT_CLOSE_DISTANCE
                    && eye_among(&e, self.tops[index], eye)
                {
                    let mut cut = e;
                    cut.m15 = fade_cut(EYE_CUT_RADIUS);
                    self.blend_close[index].push(cut);
                    continue;
                }
                match lod_at(distance_sq, close) {
                    Lod::Close => self.close_lists[index].push(e),
                    Lod::Blend(share) => {
                        let mut close = e;
                        close.m15 = fade_close(share);
                        self.blend_close[index].push(close);
                        let mut near = e;
                        near.m15 = fade_near(share);
                        self.blend_near[index].push(near);
                    }
                    Lod::Near => self.lists[index].push(e),
                }
            }
        }
        for (list, crops) in self.lists.iter_mut().zip(&self.crops) {
            list.extend_from_slice(crops);
        }
    }

    /// Bounds of every chunk, for the shadow fit.
    pub(super) fn bounds(&self) -> impl Iterator<Item = ([f32; 3], f32)> + '_ {
        self.chunks.iter().map(|c| (c.centre, c.radius))
    }

    /// Draws this frame's whole instances (near, far and close) with `material`, setting each
    /// mesh's snow on `shader`.
    pub(super) fn draw(
        &self,
        world: &mut impl RaylibDraw3D,
        shader: &mut Shader,
        material: &WeakMaterial,
    ) {
        let mut pass = Pass::new(world, shader, material);
        for (index, list) in self.lists.iter().enumerate() {
            self.draw_list(&mut pass, index, &self.meshes[index], list);
        }
        for (index, list) in self.far_lists.iter().enumerate() {
            self.draw_list(&mut pass, index, &self.far_meshes[index], list);
        }
        for (index, list) in self.close_lists.iter().enumerate() {
            if let Some(mesh) = &self.close_meshes[index] {
                self.draw_list(&mut pass, index, mesh, list);
            }
        }
    }

    /// Draws this frame's blending instances, both meshes of each on their parts of the
    /// screen-door pattern, with `material`, whose shader must keep the fade.
    pub(super) fn draw_blended(
        &self,
        world: &mut impl RaylibDraw3D,
        shader: &mut Shader,
        material: &WeakMaterial,
    ) {
        let mut pass = Pass::new(world, shader, material);
        for (index, list) in self.blend_close.iter().enumerate() {
            if let Some(mesh) = &self.close_meshes[index] {
                self.draw_list(&mut pass, index, mesh, list);
            }
        }
        for (index, list) in self.blend_near.iter().enumerate() {
            self.draw_list(&mut pass, index, &self.meshes[index], list);
        }
    }

    /// Draws `list` with `mesh`, a version of variant `index`, setting its snow first.
    fn draw_list<W: RaylibDraw3D>(
        &self,
        pass: &mut Pass<'_, W>,
        index: usize,
        mesh: &Mesh,
        list: &[Matrix],
    ) {
        if list.is_empty() {
            return;
        }
        let [on, line, colour] = pass.snow;
        match self.snow[index] {
            Some((height, tone)) => {
                pass.shader.set_shader_value(on, 1_i32);
                pass.shader.set_shader_value(line, height);
                pass.shader.set_shader_value(colour, tone);
            }
            None => pass.shader.set_shader_value(on, 0_i32),
        }
        let crop = !self.crops[index].is_empty();
        if crop {
            // Blades are single quads, seen from both sides.
            // SAFETY: render thread with an active GL context; restored below.
            unsafe { raylib::ffi::rlDisableBackfaceCulling() }
        }
        pass.world.draw_instances(mesh, pass.material.clone(), list);
        if crop {
            // SAFETY: as above; raylib's default is culling on.
            unsafe { raylib::ffi::rlEnableBackfaceCulling() }
        }
    }

    /// Draws the casters within reach of `eye` that the light box `touches` into the shadow
    /// map with `depth`, using the coarse meshes.
    pub(super) fn draw_casters(
        &self,
        pass: &mut impl RaylibDraw3D,
        depth: &WeakMaterial,
        eye: [f32; 3],
        touches: &dyn Fn([f32; 3], f32) -> bool,
        scratch: &mut Vec<Matrix>,
    ) {
        let reached: Vec<&ChunkGpu> = self
            .chunks
            .iter()
            .filter(|chunk| {
                let d = [0, 1, 2].map(|k| chunk.centre[k] - eye[k]);
                let distance = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                distance - chunk.radius < OBJECT_SHADOW_DISTANCE
                    && touches(chunk.centre, chunk.radius)
            })
            .collect();
        for (index, mesh) in self.far_meshes.iter().enumerate() {
            scratch.clear();
            for chunk in &reached {
                // A chunk's instances are sorted by mesh.
                let from = chunk
                    .placed
                    .partition_point(|p| usize::from(p.mesh) < index);
                scratch.extend(
                    chunk.placed[from..]
                        .iter()
                        .take_while(|p| usize::from(p.mesh) == index)
                        .filter(|p| !p.hidden && !p.built_over)
                        .map(|p| p.transform),
                );
            }
            scratch.extend_from_slice(&self.crops[index]);
            if !scratch.is_empty() {
                pass.draw_instances(mesh, depth.clone(), scratch);
            }
        }
    }
}

/// What one batch of feature draws goes to: the world, the object shader and its material, and
/// the locations of the shader's snow uniforms (on, line, colour).
struct Pass<'a, W> {
    world: &'a mut W,
    shader: &'a mut Shader,
    material: &'a WeakMaterial,
    snow: [i32; 3],
}

impl<'a, W> Pass<'a, W> {
    fn new(world: &'a mut W, shader: &'a mut Shader, material: &'a WeakMaterial) -> Self {
        let snow =
            ["hasSnow", "snowLine", "snowColour"].map(|name| shader.get_shader_location(name));
        Self {
            world,
            shader,
            material,
            snow,
        }
    }
}

fn chunk_gpu(chunk: &FeatureChunk) -> ChunkGpu {
    let mut gpu = ChunkGpu {
        centre: chunk.centre,
        radius: chunk.radius,
        placed: chunk
            .instances
            .iter()
            .map(|i| Placed {
                mesh: i.mesh,
                transform: matrix_of(&i.transform),
                tint: i.transform[3],
                tile: i.tile,
                hidden: false,
                built_over: false,
            })
            .collect(),
    };
    // Sorted by mesh, so the shadow pass finds each mesh's casters in one run (stable, so tile
    // order within a mesh).
    gpu.placed.sort_by_key(|p| p.mesh);
    gpu
}

/// Uploads a land chunk with its material attributes.
pub(super) fn upload_land(
    thread: &RaylibThread,
    chunk: &ChunkMesh,
    attributes: &crate::materials::MaterialAttributes,
) -> Option<Mesh> {
    let positions: Vec<Vector3> = chunk
        .positions
        .iter()
        .map(|p| Vector3::new(p[0], p[1], p[2]))
        .collect();
    let normals: Vec<Vector3> = chunk
        .normals
        .iter()
        .map(|n| Vector3::new(n[0], n[1], n[2]))
        .collect();
    let colors: Vec<Color> = chunk
        .colors
        .iter()
        .map(|c| Color::new(c[0], c[1], c[2], c[3]))
        .collect();
    let texcoords: Vec<Vector2> = attributes
        .texcoords
        .iter()
        .map(|t| Vector2::new(t[0], t[1]))
        .collect();
    let texcoords2: Vec<Vector2> = attributes
        .texcoords2
        .iter()
        .map(|t| Vector2::new(t[0], t[1]))
        .collect();
    let tangents: Vec<raylib::prelude::Vector4> = attributes
        .tangents
        .iter()
        .map(|t| raylib::prelude::Vector4::new(t[0], t[1], t[2], t[3]))
        .collect();
    if texcoords.len() != positions.len() {
        return upload(thread, chunk);
    }
    let mut builder = Mesh::gen_mesh(&positions, &texcoords);
    builder.normals(&normals);
    builder.colors(&colors);
    builder.texcoords2(&texcoords2);
    builder.tangents(&tangents);
    if !chunk.indices.is_empty() {
        builder.indices(&chunk.indices);
    }
    match builder.build(thread) {
        Ok(mesh) => Some(mesh),
        Err(error) => {
            eprintln!("rom-render: could not upload a land mesh: {error:?}");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vertex_shaders_get_the_materials_without_derivatives() {
        let source = expand_vertex("/*NOISE*/\n/*MATERIALS*/");
        assert!(source.contains("float fbm(") && source.contains("vec4 grassMaterial("));
        for derivative in ["dFdx", "dFdy", "fwidth"] {
            assert!(!source.contains(derivative), "{derivative}");
        }
        assert!(NOISE.contains(NOISE_FRAGMENT_ONLY));
    }

    #[test]
    fn objects_at_full_detail_never_discard_and_test_depth_early() {
        let faded = expand(OBJECT_FS);
        assert!(
            faded.contains(OBJECT_FADE),
            "the fade is still in object.fs"
        );
        let solid = object_fs_solid();
        assert!(!solid.contains("discard"));
        assert!(solid.starts_with("#version 330\n#ifdef GL_ARB_shader_image_load_store\n"));
        assert!(solid.contains("layout(early_fragment_tests) in;"));
        assert_eq!(
            solid.len(),
            faded.len() - OBJECT_FADE.len() + EARLY_DEPTH_TEST.len()
        );
    }

    /// What the object shader keeps of an instance with `fade` at pattern value `screen`.
    fn keeps(fade: f32, screen: f32) -> bool {
        if fade < 0.0 {
            screen >= -1.0 - fade
        } else {
            screen < fade
        }
    }

    #[test]
    fn trees_blend_from_close_to_near_without_gaps_or_overlap() {
        let square = |d: f32| d * d;
        assert_eq!(lod_at(0.0, true), Lod::Close);
        assert_eq!(
            lod_at(square(OBJECT_CLOSE_DISTANCE - 0.1), true),
            Lod::Close
        );
        assert_eq!(
            lod_at(square(OBJECT_CLOSE_DISTANCE - 0.1), false),
            Lod::Near
        );
        let end = OBJECT_CLOSE_DISTANCE + OBJECT_CLOSE_BLEND;
        assert_eq!(lod_at(square(end), true), Lod::Near);
        assert!(end < OBJECT_NEAR_DISTANCE);
        // Across the band the close mesh's share falls steadily from all to none.
        let mut last = 1.0;
        for step in 0..=60 {
            let d = OBJECT_CLOSE_DISTANCE + OBJECT_CLOSE_BLEND * step as f32 / 60.0;
            let share = match lod_at(square(d), true) {
                Lod::Close => 1.0,
                Lod::Blend(share) => share,
                Lod::Near => 0.0,
            };
            assert!(share <= last, "{d}");
            last = share;
            // Every pattern value is drawn by exactly one of the two meshes.
            if let Lod::Blend(share) = lod_at(square(d), true) {
                for k in 0..1024 {
                    let screen = k as f32 / 1024.0;
                    assert!(
                        keeps(fade_close(share), screen) != keeps(fade_near(share), screen),
                        "{share} {screen}"
                    );
                }
            }
        }
        assert_eq!(last, 0.0);
        // A whole instance keeps every pixel.
        assert!((0..1024).all(|k| keeps(1.0, k as f32 / 1024.0)));
    }

    #[test]
    fn an_eye_among_a_crown_cuts_only_that_tree_open() {
        // A tree 5 tiles tall standing at (10, 0, 0) along +x, the way a planet tilts it,
        // scaled by 1.2: its top is 6 tiles up.
        let mut tree = Matrix::identity();
        (tree.m0, tree.m1, tree.m4, tree.m5) = (0.0, -1.2, 1.2, 0.0);
        (tree.m12, tree.m13, tree.m14) = (10.0, 0.0, 0.0);
        // Among its crown, 5.5 tiles up and two tiles aside.
        assert!(eye_among(&tree, 5.0, [15.5, 2.0, 0.0]));
        // Above it, beside it, under the ground.
        assert!(!eye_among(&tree, 5.0, [16.5, 0.0, 0.0]));
        assert!(!eye_among(&tree, 5.0, [14.0, 0.0, EYE_AMONG_RADIUS + 0.2]));
        assert!(!eye_among(&tree, 5.0, [9.0, 0.0, 0.0]));
        // A cut instance keeps every pixel of the pattern; only the sphere round the eye goes.
        let cut = fade_cut(EYE_CUT_RADIUS);
        assert!(cut > 1.5 && (0..1024).all(|k| keeps(cut, k as f32 / 1024.0)));
        assert!(
            OBJECT_FADE
                .contains("fragFade > 1.5 && fragProgram == 7 && distance(fragWorld, viewPosition) < fragFade - 1.0")
        );
    }

    #[test]
    fn noise_texture_carries_the_next_slice_in_green() {
        let pixels = noise_pixels();
        assert_eq!(pixels.len(), NOISE_SIZE * NOISE_SIZE * 4);
        let at = |x: usize, y: usize| &pixels[(y * NOISE_SIZE + x) * 4..][..4];
        for (x, y) in [(0, 0), (10, 200), (250, 250), (219, 239)] {
            let shifted = at((x + 37) % NOISE_SIZE, (y + 17) % NOISE_SIZE)[0];
            assert_eq!(at(x, y)[1], shifted);
        }
        // Values spread over the whole range.
        let reds: Vec<u8> = pixels.as_chunks::<4>().0.iter().map(|p| p[0]).collect();
        assert!(reds.iter().any(|&r| r < 16) && reds.iter().any(|&r| r > 240));
        assert_eq!(pixels, noise_pixels());
    }
}
