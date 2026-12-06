#version 330
// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
// Winter lights (task 222): a bright core and a soft halo, drawn added to the picture (no bloom
// in the standard game).
in vec2 fragUv;
in vec3 fragColour;
in float fragGlow;
out vec4 finalColor;
void main() {
    float r = length(fragUv - 0.5) * 2.0;
    float core = 1.0 - smoothstep(0.12, 0.3, r);
    float halo = pow(max(1.0 - r, 0.0), 2.0) * 0.7;
    float glow = (core + halo) * fragGlow;
    if (glow < 0.004) discard;
    finalColor = vec4(mix(fragColour, vec3(1.0), core * 0.55), min(glow, 1.0));
}
