#version 330
// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
// The cloud layer (task 222): the body's climate state (cloudState, its red channel the cloud
// margin of rom-climate's weather, in standard deviations of the noise) at the direction of the
// fragment, sharpened by a little fine noise so the clouds have edges up close; white where the
// light that represents the sun reaches it, dark on the night side. `opacity` fades the layer
// with the zoom; `detail` (0 to 1) how much fine noise shows.
in vec3 fragDir;
in vec3 fragWorld;
out vec4 finalColor;
uniform sampler2D cloudState;
uniform vec3 centre;
uniform vec3 toLight;
uniform float opacity;
uniform float detail;
/*NOISE*/
void main() {
    vec3 d = normalize(fragDir);
    vec2 uv = vec2(atan(d.z, d.x) * 0.159154943 + 0.5, acos(clamp(d.y, -1.0, 1.0)) * 0.318309886);
    float margin = texture(cloudState, uv).r;
    float fine = valueNoise(d * 38.0) * 0.6 + valueNoise(d * 97.0 + vec3(3.1, 7.7, 1.3)) * 0.4;
    float cloud = smoothstep(-0.25, 0.25, margin + (fine - 0.5) * 0.8 * detail);
    float alpha = cloud * opacity;
    if (alpha < 0.004) discard;
    vec3 normal = normalize(fragWorld - centre);
    float sun = dot(normal, toLight);
    float day = smoothstep(-0.1, 0.15, sun);
    vec3 lit = mix(vec3(0.035, 0.04, 0.06), vec3(0.6 + 0.42 * max(sun, 0.0)), day);
    // Thick cloud is a little greyer underneath.
    vec3 colour = mix(vec3(0.99, 0.99, 1.0), vec3(0.8, 0.82, 0.86), smoothstep(0.5, 2.0, margin));
    finalColor = vec4(colour * lit, alpha);
}
