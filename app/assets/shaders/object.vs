#version 330
// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
// Baked feature objects and crop rows, instanced. The vertex alpha is the program id of the
// part in its low five bits; on a tree's leaves (task 228) the two bits above carry the tree's
// key (its autumn colour and timing) and the top bit says the leaves are evergreen. Foliage,
// bark and crops sway with the wind, more towards their tops; above 1.6 tiles a tall tree's
// trunk and crown move together as one (task 231). The instance
// transform's spare cells (m3, m7, m11) carry its tint: fog of war times a variation; m15
// carries the fade of a tree blending between its close and near meshes (1 = none).
in vec3 vertexPosition;
in vec3 vertexNormal;
in vec4 vertexColor;
in mat4 instanceTransform;
uniform mat4 mvp;
uniform float time;
out vec3 fragNormal;
out vec3 fragWorld;
out vec3 fragColour;
flat out vec3 fragTint;
flat out int fragProgram;
flat out float fragFade;
// The instance's origin, on the ground under it: where its climate's snow is read (task 225).
flat out vec3 fragBase;
// The leaf bits of the vertex alpha (task 228): the tree's key in bits 0 and 1, evergreen in 2.
flat out int fragLeaf;
// The tree's autumn key (0 to 1): its two bits, shifted by a hash of its tile and a slow wave
// across the land, so a wood is mottled in stands.
flat out float fragKey;
// The leaves' state and the vegetation's green at the instance's origin (task 228).
flat out vec4 fragSeason;
/*CLIMATE*/
void main() {
    mat4 transform = instanceTransform;
    fragTint = vec3(transform[0][3], transform[1][3], transform[2][3]);
    transform[0][3] = 0.0;
    transform[1][3] = 0.0;
    transform[2][3] = 0.0;
    fragFade = transform[3][3];
    fragBase = transform[3].xyz;
    fragSeason = climateLeafState(fragBase);
    transform[3][3] = 1.0;
    int tag = int(vertexColor.a * 255.0 + 0.5);
    int program = tag & 31;
    fragLeaf = tag >> 5;
    vec3 base = transform[3].xyz;
    float tile = fract(sin(dot(base, vec3(12.9898, 78.233, 37.719))) * 43758.5453);
    float stand = sin(dot(base, vec3(0.11, 0.083, 0.097))) * sin(dot(base, vec3(-0.067, 0.12, 0.074)));
    fragKey = fract(float(fragLeaf & 3) * 0.25 + 0.25 * tile + 0.45 * stand);
    vec3 local = vertexPosition;
    if (program >= 7 && program <= 9) {
        float phase = dot(transform[3].xyz, vec3(0.37, 0.71, 0.53));
        float bend = clamp(local.y, 0.0, 1.6);
        bend *= bend;
        float amount = program == 9 ? 0.16 : 0.03;
        float gust = 0.6 + 0.4 * sin(time * 0.6 + phase * 0.3);
        local.x += sin(time * 1.6 + phase) * amount * gust * bend;
        local.z += cos(time * 1.2 + phase * 1.3) * amount * 0.5 * gust * bend;
    }
    vec4 world = transform * vec4(local, 1.0);
    fragWorld = world.xyz;
    // The instance axes are orthogonal (a turn and a scale per axis), so the inverse transpose
    // is each axis divided by its squared length.
    vec3 ax = transform[0].xyz;
    vec3 ay = transform[1].xyz;
    vec3 az = transform[2].xyz;
    fragNormal = ax * (vertexNormal.x / dot(ax, ax)) + ay * (vertexNormal.y / dot(ay, ay))
               + az * (vertexNormal.z / dot(az, az));
    fragColour = vertexColor.rgb;
    fragProgram = program;
    gl_Position = mvp * world;
}
