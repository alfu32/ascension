// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! A test-only edition (task 199) that proves every hook is called: it tints the sea through a
//! shader replacement and patterns it with a texture of its own bound to the sea's program
//! (task 207), draws the beam troopers as boxes and the riflemen with a material of its own,
//! tints the shots green and marks each one in flight, draws one fog quad before the eye, rings
//! every body with air seen from space, frames the picture in red after the world, prints the
//! frame's world data once, replaces one interface sound and runs a mixer stage. For the climate
//! (task 222) it says when each planet's climate is baked, draws the loaded planet's cloud layer
//! as a cyan wire shell in place of the game's and the winter lights as green balls. It is an example, never built into a release or shipped, and holds no content of any
//! edition. Run it as the game: `cargo run --release -p rom-app --example hooks_probe -- <args>`.

use std::collections::BTreeSet;
use std::process::ExitCode;
use std::sync::Arc;

use rom_app::Edition;
use rom_app::rom_audio::{Category, EditionSound, MixStage, SoundId, SoundOverrides, Surroundings};
use rom_app::rom_render::raylib::prelude::{
    Color, RaylibDraw, RaylibDraw3D, RaylibHandle, RaylibMaterial, RaylibTextureModeExt,
    RaylibThread, Rectangle, RenderTexture2D, Shader, Vector3, WeakMaterial,
};
use rom_app::rom_render::rom_climate::Baked;
use rom_app::rom_render::{
    Atmosphere, BodyInView, Cockpit, FrameContext, MaterialLook, ModelLook, ModelOverride,
    ModelSpec, PartShape, PartSpec, Program, ProjectileGeometry, RenderExtension, SamplerTexture,
    ShaderSource, Shots, WinterLight, WorldPass, bake_model, draw_cockpit,
};

/// A plain instanced shader for the probe's material: the game's instance layout (owner colour
/// in the spare cells), lit flat in the owner colour.
const PLAIN_VS: &str = "#version 330
in vec3 vertexPosition;
in vec3 vertexNormal;
in mat4 instanceTransform;
uniform mat4 mvp;
flat out vec3 team;
out vec3 normal;
void main() {
    mat4 t = instanceTransform;
    team = vec3(t[0][3], t[1][3], t[2][3]);
    t[0][3] = 0.0; t[1][3] = 0.0; t[2][3] = 0.0; t[3][3] = 1.0;
    normal = normalize(mat3(t) * vertexNormal);
    gl_Position = mvp * t * vec4(vertexPosition, 1.0);
}
";
const PLAIN_FS: &str = "#version 330
flat in vec3 team;
in vec3 normal;
out vec4 finalColor;
void main() {
    finalColor = vec4(mix(team, vec3(1.0, 1.0, 0.0), 0.5) * (0.6 + 0.4 * abs(normal.y)), 1.0);
}
";

/// The probe's render extension; it says once on standard error when each hook is first called.
struct Probe {
    _shader: Shader,
    material: WeakMaterial,
    /// A checker texture bound to the sea's program (task 207).
    clouds: RenderTexture2D,
    said: BTreeSet<String>,
}

impl Probe {
    fn say(&mut self, what: String) {
        if self.said.insert(what.clone()) {
            eprintln!("hooks-probe: {what}");
        }
    }
}

impl RenderExtension for Probe {
    fn shader(&mut self, name: &str, vertex: &str, fragment: &str) -> Option<ShaderSource> {
        self.say(format!("shader {name}"));
        if name != "sea" {
            return None;
        }
        // The sea, half magenta: the last statement of its fragment program tints it, patterned
        // by the probe's texture (task 207).
        let end = fragment.rfind('}')?;
        let head = fragment.find('\n')? + 1;
        let fragment = format!(
            "{}uniform sampler2D probeClouds;\n{}    finalColor.rgb = mix(finalColor.rgb, vec3(0.9, 0.1, 0.8), 0.5) * (0.5 + 0.5 * texture(probeClouds, gl_FragCoord.xy / 64.0).r);\n}}\n",
            &fragment[..head],
            &fragment[head..end]
        );
        Some(ShaderSource {
            vertex: vertex.to_owned(),
            fragment,
        })
    }

    fn samplers(&mut self, name: &str) -> Vec<SamplerTexture> {
        self.say(format!("samplers {name}"));
        vec![SamplerTexture {
            sampler: "probeClouds".into(),
            texture: self.clouds.texture.id,
        }]
    }

    fn body_in_space(
        &mut self,
        world: &mut WorldPass<'_, '_, '_>,
        body: &BodyInView,
        _frame: &FrameContext,
    ) {
        self.say(format!(
            "body_in_space {:?} air {} globe {}",
            body.kind, body.air, body.globe
        ));
        if body.air && !body.globe {
            let [x, y, z] = body.centre;
            world.draw_sphere_wires(
                Vector3::new(x, y, z),
                body.radius * 1.15,
                8,
                16,
                Color::new(255, 255, 255, 200),
            );
        }
    }

    fn climate_baked(&mut self, body: u32, baked: &Arc<Baked>) {
        self.say(format!(
            "climate_baked body {body} ({} x {})",
            baked.width, baked.height
        ));
    }

    fn cloud_layer(
        &mut self,
        world: &mut WorldPass<'_, '_, '_>,
        body: &BodyInView,
        frame: &FrameContext,
    ) -> bool {
        self.say(format!("cloud_layer {:?} globe {}", body.kind, body.globe));
        if !body.globe {
            return false;
        }
        // The loaded planet's layer, replaced by a cyan wire shell at its height.
        let radius = frame
            .climate
            .as_ref()
            .map_or(body.radius * 1.05, |c| c.cloud_radius);
        let [x, y, z] = body.centre;
        world.draw_sphere_wires(
            Vector3::new(x, y, z),
            radius,
            12,
            24,
            Color::new(60, 230, 255, 180),
        );
        true
    }

    fn winter_lights(
        &mut self,
        world: &mut WorldPass<'_, '_, '_>,
        lights: &[WinterLight],
        _frame: &FrameContext,
    ) -> bool {
        if !lights.is_empty() {
            self.say("winter_lights called with lights in view".into());
        }
        // Each light a small green ball, as bright as its building's winter is deep.
        for light in lights {
            let [x, y, z] = light.position;
            let g = (90.0 + 165.0 * light.strength) as u8;
            world.draw_sphere(Vector3::new(x, y, z), 0.06, Color::new(30, g, 60, 255));
        }
        true
    }

    fn stellarators(
        &mut self,
        world: &mut WorldPass<'_, '_, '_>,
        rings: &[rom_app::rom_render::StellaratorInView],
        _frame: &FrameContext,
    ) -> bool {
        if !rings.is_empty() {
            self.say("stellarators called with a ring at work in view".into());
        }
        // A yellow line through each ring's opening, front to back; the game's light and lens
        // stay.
        for ring in rings {
            let centre: [f32; 3] =
                std::array::from_fn(|i| ring.origin[i] + ring.up[i] * ring.opening_height);
            let end = |s: f32| {
                let p: [f32; 3] = std::array::from_fn(|i| centre[i] + ring.through[i] * s);
                Vector3::new(p[0], p[1], p[2])
            };
            world.draw_line3D(end(-3.0), end(3.0), Color::new(255, 230, 40, 255));
        }
        false
    }

    fn model(&mut self, look: &ModelLook) -> Option<ModelOverride> {
        if look.id.starts_with("unit.beam_trooper@") {
            self.say(format!("model {} replaced by a box", look.id));
            let glow = MaterialLook {
                program: Program::Emissive,
                colour: [1.0, 0.2, 0.9],
                colour_alt: [1.0, 0.5, 0.95],
                scale: 1.0,
            };
            let spec = ModelSpec {
                parts: vec![
                    PartSpec::new("box", PartShape::Box, glow)
                        .knob("w", 0.5)
                        .knob("d", 0.5)
                        .knob("h", 1.6),
                ],
            };
            return Some(ModelOverride {
                baked: Some(bake_model(&spec)),
                material: None,
            });
        }
        if look.id.starts_with("unit.rifleman@") {
            self.say(format!("model {} drawn with the probe's material", look.id));
            return Some(ModelOverride {
                baked: None,
                material: Some(self.material.clone()),
            });
        }
        None
    }

    fn shots(
        &mut self,
        world: &mut WorldPass<'_, '_, '_>,
        shots: &Shots<'_>,
        geometry: &mut ProjectileGeometry,
    ) {
        let flying: Vec<_> = shots.flights().filter(|f| !f.landed).collect();
        if !flying.is_empty() {
            self.say("shots called with flights in the air".into());
        }
        // Every glow and line the game draws, green.
        for tri in &mut geometry.glow {
            tri.colour = [40, 255, 60, tri.colour[3]];
        }
        for line in &mut geometry.lines {
            line.colour = [40, 255, 60, line.colour[3]];
        }
        // A small yellow ball on each projectile in flight.
        for flight in flying {
            let [x, y, z] = flight.position;
            world.draw_sphere(Vector3::new(x, y, z), 0.12, Color::new(255, 230, 0, 255));
        }
    }

    fn atmosphere(
        &mut self,
        stage: Atmosphere,
        world: &mut WorldPass<'_, '_, '_>,
        frame: &FrameContext,
    ) {
        self.say(format!("atmosphere {stage:?}"));
        if stage != Atmosphere::AfterWorld {
            return;
        }
        // One grey fog quad across the lower half of the view, a third of the way to the point
        // looked at.
        let d: [f32; 3] = std::array::from_fn(|i| frame.target[i] - frame.eye[i]);
        let at: [f32; 3] = std::array::from_fn(|i| frame.eye[i] + d[i] / 3.0);
        let length = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-3);
        let f = d.map(|c| c / length);
        let u = frame.up;
        let r = [
            f[1] * u[2] - f[2] * u[1],
            f[2] * u[0] - f[0] * u[2],
            f[0] * u[1] - f[1] * u[0],
        ];
        let half = length / 6.0;
        let corner = |a: f32, b: f32| {
            Vector3::new(
                at[0] + (r[0] * a + u[0] * b) * half,
                at[1] + (r[1] * a + u[1] * b) * half,
                at[2] + (r[2] * a + u[2] * b) * half,
            )
        };
        let fog = Color::new(225, 230, 240, 150);
        let (a, b, c, e) = (
            corner(-1.0, -1.0),
            corner(1.0, -1.0),
            corner(1.0, 0.0),
            corner(-1.0, 0.0),
        );
        for (p, q, s) in [(a, b, c), (a, c, e), (a, c, b), (a, e, c)] {
            world.draw_triangle3D(p, q, s, fog);
        }
    }

    fn post_process(
        &mut self,
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        image: &mut RenderTexture2D,
        frame: &FrameContext,
    ) {
        self.say(format!("post_process (planet {})", frame.planet));
        if frame.planet && self.said.insert("frame data".into()) {
            eprintln!(
                "hooks-probe: frame seed {} air {} wind {:.0}° {:.2} season {:.3} ground {:?} biome {:?} relief {:.2} controlled {:?}",
                frame.seed,
                frame.air,
                frame.wind.bearing_deg,
                frame.wind.strength,
                frame.season.local,
                frame.ground_terrain().map(|t| t.key.as_str()),
                frame
                    .biome
                    .as_ref()
                    .and_then(|b| frame.world.dominant(b))
                    .map(|t| t.key.as_str()),
                frame.biome.map_or(0.0, |b| b.relief()),
                frame.controlled.map(|c| (c.entity, c.view)),
            );
        }
        // The climate of the planet drawn (task 222), once it is baked.
        if let Some(climate) = &frame.climate
            && self.said.insert("climate frame".into())
        {
            eprintln!(
                "hooks-probe: climate frame body {} from surface {} year {:.3} clouds {} seasons {} winter lights {}",
                climate.body,
                climate.from_surface,
                climate.year,
                climate.settings.clouds,
                climate.settings.seasons,
                climate.settings.winter_lights,
            );
        }
        // The unit under direct control (task 207): once when steered, once when moving and
        // once after it fired.
        if let Some(unit) = frame.controlled {
            let stage = if unit.since_fired.is_some() {
                "fired"
            } else if unit.speed > 0.2 {
                "moving"
            } else {
                "steered"
            };
            if self.said.insert(format!("controlled {stage}")) {
                eprintln!("hooks-probe: controlled {stage}: {unit:?}");
            }
        }
        let (w, h) = (image.texture.width as f32, image.texture.height as f32);
        let mut d = rl.begin_texture_mode(thread, image);
        d.draw_rectangle_lines_ex(Rectangle::new(0.0, 0.0, w, h), 8.0, Color::RED);
    }

    /// The pilot's view (task 211): the community cockpit, then a red bar over its top edge.
    fn cockpit(
        &mut self,
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        image: &mut RenderTexture2D,
        cockpit: &Cockpit,
        frame: &FrameContext,
    ) {
        self.say(format!(
            "cockpit ({:?}, pilot {})",
            cockpit.kind,
            frame.controlled.is_some_and(|c| c.pilot)
        ));
        draw_cockpit(rl, thread, image, cockpit);
        let [x, y, w, _] = cockpit.area;
        let mut d = rl.begin_texture_mode(thread, image);
        d.draw_rectangle_rec(Rectangle::new(x, y, w, 4.0), Color::RED);
    }
}

/// A mixer stage that passes the sound through and says when it first runs.
struct Stage {
    said: bool,
    /// Whether it printed the built-up place once.
    heard: bool,
}

impl MixStage for Stage {
    fn process(&mut self, category: Category, _: bool, _: &mut [f32], rate: u32) {
        if !self.said {
            self.said = true;
            eprintln!("hooks-probe: mixer stage runs ({category:?}, {rate} Hz)");
        }
    }

    fn surroundings(&mut self, surroundings: &Surroundings) {
        if surroundings.buildings > 0 && !self.heard {
            self.heard = true;
            eprintln!(
                "hooks-probe: surroundings {} buildings, built-up {:.2}",
                surroundings.buildings, surroundings.built_up
            );
        }
    }
}

fn main() -> ExitCode {
    let mut overrides = SoundOverrides::new();
    // The error cue plays the generated click: the replacement goes by name.
    let click = SoundId::from_name("ui.click").or_else(|| SoundId::all().next());
    if let Some(click) = click {
        overrides.insert("ui.error", click.bytes());
    }
    rom_app::run(Edition {
        name: "Ascension hooks probe".into(),
        app_id: "ascension-hooks-probe".into(),
        render: Arc::new(|rl: &mut RaylibHandle, thread: &RaylibThread| {
            let shader = rl.load_shader_from_memory(thread, Some(PLAIN_VS), Some(PLAIN_FS));
            let mut material = rl.load_material_default(thread);
            material.set_shader(&shader);
            // A checker of four squares, drawn into a texture of the probe's own.
            let mut clouds = rl
                .load_render_texture(thread, 64, 64)
                .expect("the probe's texture loads");
            {
                let mut d = rl.begin_texture_mode(thread, &mut clouds);
                d.clear_background(Color::WHITE);
                d.draw_rectangle(0, 0, 32, 32, Color::BLACK);
                d.draw_rectangle(32, 32, 32, 32, Color::BLACK);
            }
            eprintln!("hooks-probe: extension made on the render thread");
            Box::new(Probe {
                _shader: shader,
                material,
                clouds,
                said: BTreeSet::new(),
            }) as Box<dyn RenderExtension>
        }),
        sound: EditionSound {
            overrides,
            stage: Some(Arc::new(|_rate| {
                Box::new(Stage {
                    said: false,
                    heard: false,
                }) as Box<dyn MixStage>
            })),
        },
    })
}
