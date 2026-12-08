#version 330
// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
// Land: map colours far out, the material programs up close (the host of the material
// library, after meshcraft's procedural.fs). `detail` follows the camera distance; each
// fragment also loses detail with its own distance from the eye. On a planet with a climate
// (task 222) the season tints the vegetation and lays snow; in autumn leaves fall on the forest
// floor (task 228).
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
        // ground; its border's lobes and blur are climateSnow's own (task 225).
        vec3 up = normalize(fragWorld);
        // The season's tone (tasks 222, 228), read here and not passed from the vertex stage: a
        // varying more costs this large program half its speed on some graphics chips (fewer
        // pixels at once). A broadleaf wood's floor (its forest-floor share times the share of
        // broadleaf trees in a wood here) seen from afar takes the colours of its crowns, in
        // stands of one noise that also mottles the open ground and lays out the fallen leaves.
        vec4 leaf = climateLeafState(fragWorld);
        float wood = 0.0;
        if (slotProgram[0] == 5) wood += fragWeightsA.x;
        if (slotProgram[1] == 5) wood += fragWeightsA.y;
        if (slotProgram[2] == 5) wood += fragWeightsA.z;
        if (slotProgram[3] == 5) wood += fragWeightsA.w;
        if (slotProgram[4] == 5) wood += fragWeightsB.x;
        if (slotProgram[5] == 5) wood += fragWeightsB.y;
        if (slotProgram[6] == 5) wood += fragWeightsB.z;
        float crowns = wood > 0.0 ? wood / max(total, 1e-3) * climateBroadleaf(fragWorld) : 0.0;
        float stands = valueNoise(fragWorld * 0.9);
        albedo = climateFoliageTone(albedo, leaf, stands, crowns);
        // Fallen leaves on the floor of a broadleaf wood and a little beyond its edge, in warm
        // patches, browning as the trees go bare; under the snow when it lies (below).
        float density = leaf.b * crowns;
        if (density > 0.004 && near > 0.002) {
            float patches = smoothstep(0.25, 0.75, stands);
            float fine = keep(9.0, px);
            float leaves = fine > 0.0 ? valueNoise(fragWorld * 9.0) : 0.5;
            float fallen = near * smoothstep(-0.12, 0.12, density * 1.3 - 0.1 - patches + 0.25 * (leaves - 0.5) * fine);
            vec3 litter = climateLitter(patches * 1.7 + leaves * 0.3, leaf.g) * (0.82 + 0.36 * leaves) * fragShade;
            albedo = mix(albedo, litter, fallen);
            height = mix(height, 0.01 * leaves, fallen);
        }
        float lying = climateSnow(fragWorld);
        if (lying > 0.0) {
            float cover = lying * smoothstep(0.2, 0.6, dot(normal, up));
            vec3 shade = min(fragShade, vec3(1.0));
            albedo = mix(albedo, SNOW_WHITE * shade * snowUnderTint(shade), cover);
            height *= 1.0 - cover;
        }
    }
    vec3 lit = normal;
    if (detail > 0.002) lit = patternBump(normal, height, fragWorld);
    finalColor = vec4(albedo * terrainLight(fragWorld, lit), 1.0);
}
