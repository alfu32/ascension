#version 330
// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
// Land: map colours far out, the material programs up close (the host of the material
// library, after meshcraft's procedural.fs). `detail` follows the camera distance; each
// fragment also loses detail with its own distance from the eye. On a planet with a climate
// (task 222) the season tints the vegetation and lays snow.
in vec3 fragNormal;
in vec4 fragColor;
in vec3 fragWorld;
in vec3 fragShade;
in vec4 fragWeightsA;
in vec3 fragWeightsB;
out vec4 finalColor;
uniform vec3 viewPosition;
uniform float detail;
uniform vec2 detailRange;
uniform int slotProgram[7];
uniform vec3 slotColour[7];
uniform vec3 slotAlt[7];
uniform float slotScale[7];
/*LIGHTING*/
/*NOISE*/
#define LAND_MATERIALS
/*MATERIALS*/
// Adds slot `i`'s material at weight `w` (the slot index is a constant at each call, so no
// local array is indexed at run time).
void addSlot(int i, float w, float px, inout vec3 sum, inout float height) {
    if (w > 0.004) {
        vec4 m = landMaterial(slotProgram[i], fragWorld, slotColour[i], slotAlt[i], slotScale[i], px);
        sum += m.rgb * w;
        height += m.a * w;
    }
}

void main() {
    vec3 normal = normalize(fragNormal);
    float px = length(fwidth(fragWorld));
    float near = detail * (1.0 - smoothstep(detailRange.x, detailRange.y, distance(viewPosition, fragWorld)));
    float total = dot(fragWeightsA, vec4(1.0)) + dot(fragWeightsB, vec3(1.0));
    vec3 albedo = fragColor.rgb;
    float height = 0.0;
    if (near > 0.002 && total > 0.002) {
        vec3 sum = vec3(0.0);
        addSlot(0, fragWeightsA.x, px, sum, height);
        addSlot(1, fragWeightsA.y, px, sum, height);
        addSlot(2, fragWeightsA.z, px, sum, height);
        addSlot(3, fragWeightsA.w, px, sum, height);
        addSlot(4, fragWeightsB.x, px, sum, height);
        addSlot(5, fragWeightsB.y, px, sum, height);
        addSlot(6, fragWeightsB.z, px, sum, height);
        float amount = near * min(total, 1.0);
        albedo = mix(fragColor.rgb, sum / total * fragShade, amount);
        height *= amount / total;
    }
    if (climateHere()) {
        // The climate (task 222): the vegetation browns as it dries or sleeps, and snow lies
        // as the latitude, the height and the season say (never by the light), on the flatter
        // ground, its edge broken by the noise.
        vec3 up = normalize(fragWorld);
        float leafy = smoothstep(0.015, 0.09, albedo.g - max(albedo.r, albedo.b));
        vec3 dormant = dot(albedo, vec3(0.3, 0.59, 0.11)) * vec3(1.22, 1.0, 0.6);
        albedo = mix(albedo, dormant, leafy * (1.0 - climateGreen(fragWorld)) * 0.55);
        float lying = climateSnow(fragWorld);
        if (lying > 0.0) {
            float level = smoothstep(0.2, 0.6, dot(normal, up));
            float edge = valueNoise(fragWorld * 0.8) * 0.6 + valueNoise(fragWorld * 3.1) * 0.4;
            float cover = smoothstep(0.05, 0.4, lying * level - (edge - 0.5) * 0.6 * (1.0 - lying));
            vec3 shade = min(fragShade, vec3(1.0));
            albedo = mix(albedo, SNOW_WHITE * shade * snowUnderTint(shade), cover);
            height *= 1.0 - cover;
        }
    }
    vec3 lit = normal;
    if (detail > 0.002) lit = patternBump(normal, height, fragWorld);
    finalColor = vec4(albedo * terrainLight(fragWorld, lit), 1.0);
}
