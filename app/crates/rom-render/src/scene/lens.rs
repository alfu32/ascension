// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The lens of an open stellarator link (task 235): what the frame holds so far is copied, and
//! the lens triangles are drawn sampling that copy bent toward the lens's centre, with ripples
//! running over it like water and a pale rim. Each triangle corner carries where it lies on the
//! disc in its colour (`overlay::LensTri`).

use crate::extension::{RenderExtension, load_shader};
use crate::overlay::LensTri;
use raylib::prelude::*;

const LENS_VS: &str = r#"#version 330
in vec3 vertexPosition;
in vec4 vertexColor;
uniform mat4 mvp;
out vec4 fragColor;
void main() {
    fragColor = vertexColor;
    gl_Position = mvp * vec4(vertexPosition, 1.0);
}
"#;

const LENS_FS: &str = r#"#version 330
in vec4 fragColor;
uniform sampler2D texture0;
uniform vec2 resolution;
uniform float time;
out vec4 finalColor;
void main() {
    vec2 p = fragColor.rg * 2.0 - 1.0;
    float r = min(length(p), 1.0);
    float k = fragColor.b;
    // The way out from the centre on the screen, and the lens's radius in pixels.
    vec2 gr = vec2(dFdx(r), dFdy(r));
    float pixels = 1.0 / max(length(gr), 1e-4);
    vec2 out_dir = gr * pixels;
    // Water: rings running out from the centre and a slow cross swell.
    float w = 0.6 * sin(r * 24.0 - time * 2.4)
        + 0.4 * sin(p.x * 9.0 + time * 1.3) * sin(p.y * 11.0 - time * 1.1);
    vec2 slope = vec2(dFdx(w), dFdy(w)) * pixels;
    // Bent toward the centre: what lies behind is magnified, most halfway out.
    vec2 offset = -out_dir * (1.0 - r * r) * r * 0.45 * pixels + slope * 0.035;
    vec2 uv = (gl_FragCoord.xy + offset * k) / resolution;
    vec3 behind = texture(texture0, clamp(uv, vec2(0.001), vec2(0.999))).rgb;
    vec3 tint = vec3(0.62, 0.86, 1.0);
    vec3 colour = mix(behind, behind * tint + tint * 0.06, 0.5 * k);
    float caustic = pow(max(w, 0.0), 4.0) * 0.22 * k;
    float rim = smoothstep(0.8, 1.0, r) * 0.55 * k;
    colour += vec3(0.6, 0.88, 1.0) * (caustic + rim);
    finalColor = vec4(colour, fragColor.a);
}
"#;

/// The lens program and the copy of the frame it samples.
pub(super) struct LensGpu {
    shader: Shader,
    copy: Option<RenderTexture2D>,
}

impl LensGpu {
    pub(super) fn load(
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        ext: &mut dyn RenderExtension,
    ) -> Self {
        Self {
            shader: load_shader(rl, thread, ext, "lens", LENS_VS, LENS_FS),
            copy: None,
        }
    }

    /// Makes the copy the size of a target `size` pixels (before the target is bound).
    pub(super) fn prepare(
        &mut self,
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        size: (i32, i32),
    ) {
        let fits = self
            .copy
            .as_ref()
            .is_some_and(|c| (c.texture.width, c.texture.height) == size);
        if !fits {
            self.copy = rl
                .load_render_texture(thread, size.0.max(1) as u32, size.1.max(1) as u32)
                .ok();
        }
    }

    /// Draws `tris` over the frame being drawn into the framebuffer `target` of `size` pixels,
    /// bending what it holds; `time` in seconds moves the ripples.
    pub(super) fn draw(&mut self, target: u32, size: (i32, i32), time: f32, tris: &[LensTri]) {
        let Some(copy) = &self.copy else {
            return;
        };
        if tris.is_empty() || (copy.texture.width, copy.texture.height) != size {
            return;
        }
        let location = self.shader.get_shader_location("resolution");
        self.shader
            .set_shader_value(location, Vector2::new(size.0 as f32, size.1 as f32));
        let location = self.shader.get_shader_location("time");
        self.shader.set_shader_value(location, time);
        let raw: raylib::ffi::Shader = *self.shader;
        // SAFETY: render thread with an active GL context inside the target's texture mode; the
        // batch is flushed before the copy so it holds everything drawn so far, the target is
        // bound again afterwards, and depth writes, culling, the texture and the program are
        // restored after the lens is drawn.
        unsafe {
            use raylib::ffi;
            ffi::rlDrawRenderBatchActive();
            ffi::rlBindFramebuffer(READ_FRAMEBUFFER, target);
            ffi::rlBindFramebuffer(DRAW_FRAMEBUFFER, copy.id);
            ffi::rlBlitFramebuffer(0, 0, size.0, size.1, 0, 0, size.0, size.1, COLOUR);
            ffi::rlBindFramebuffer(FRAMEBUFFER, target);
            ffi::rlDisableDepthMask();
            ffi::rlDisableBackfaceCulling();
            ffi::BeginShaderMode(raw);
            for tri in tris {
                ffi::rlBegin(ffi::RL_TRIANGLES as i32);
                ffi::rlSetTexture(copy.texture.id);
                for (p, c) in tri.v.iter().zip(&tri.colours) {
                    ffi::rlColor4ub(c[0], c[1], c[2], c[3]);
                    ffi::rlVertex3f(p[0], p[1], p[2]);
                }
                ffi::rlEnd();
            }
            ffi::rlDrawRenderBatchActive();
            ffi::rlSetTexture(0);
            ffi::EndShaderMode();
            ffi::rlEnableBackfaceCulling();
            ffi::rlEnableDepthMask();
        }
    }
}

/// GL framebuffer targets and the colour bit of a blit.
const READ_FRAMEBUFFER: u32 = 0x8CA8;
const DRAW_FRAMEBUFFER: u32 = 0x8CA9;
const FRAMEBUFFER: u32 = 0x8D40;
const COLOUR: i32 = 0x4000;
