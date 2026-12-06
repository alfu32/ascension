#version 330
// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
// Winter lights (task 222): one small quad per light, turned to face the eye. The instance
// transform carries the light's place in its last column, its colour in the spare cells
// (m3, m7, m11), its phase in m0 and its winter strength in m1. Brightest at dusk and at night,
// faint by day; each point flickers and chases along its string at its own phase. Never
// smaller than a few pixels across.
in vec3 vertexPosition;
in vec2 vertexTexCoord;
in mat4 instanceTransform;
uniform mat4 mvp;
uniform mat4 matView;
uniform vec3 viewPosition;
uniform vec3 toSun;
uniform float time;
uniform float pixelAngle;
out vec2 fragUv;
out vec3 fragColour;
out float fragGlow;
void main() {
    vec3 centre = instanceTransform[3].xyz;
    float phase = instanceTransform[0][0];
    float strength = instanceTransform[0][1];
    fragColour = vec3(instanceTransform[0][3], instanceTransform[1][3], instanceTransform[2][3]);
    float away = distance(viewPosition, centre);
    float size = max(0.1, away * pixelAngle * 9.0);
    vec3 right = vec3(matView[0][0], matView[1][0], matView[2][0]);
    vec3 up = vec3(matView[0][1], matView[1][1], matView[2][1]);
    vec3 position = centre + (right * vertexPosition.x + up * vertexPosition.z) * size;
    float sunHeight = dot(normalize(centre), toSun);
    float dark = 1.0 - smoothstep(-0.06, 0.28, sunHeight);
    float chase = 0.5 + 0.5 * sin(time * 2.1 - phase * 37.0);
    float flicker = 0.75 + 0.25 * sin(time * 7.3 + phase * 91.0);
    fragGlow = smoothstep(0.0, 0.35, strength) * mix(0.15, 1.0, dark) * mix(0.35, 1.0, chase) * flicker;
    fragUv = vertexTexCoord;
    gl_Position = mvp * vec4(position, 1.0);
}
