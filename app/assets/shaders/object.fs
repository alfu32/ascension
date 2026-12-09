#version 330
// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
// Baked feature objects up close: the part's program over its baked colour, snow on upward faces
// (the climate's on a planet with one, task 222; else above the snow line), lit and shadowed
// like the ground. The objects fade in and out
// with the material level of detail by a screen-door pattern, and a tree blending between its
// close and near meshes draws each on its own part of the same pattern: a fade f >= 0 keeps the
// pattern values below f, a fade -1 - f those from f up. A fade above 1.5 keeps the whole pattern
// and cuts away the leaves within f - 1 tiles of the eye: a tree the eye is among (task 231).
in vec3 fragNormal;
in vec3 fragWorld;
in vec3 fragColour;
flat in vec3 fragTint;
flat in int fragProgram;
flat in float fragFade;
flat in vec3 fragBase;
flat in int fragLeaf;
flat in float fragKey;
flat in vec4 fragSeason;
out vec4 finalColor;
uniform float detail;
uniform float planetRadius;
uniform int hasSnow;
uniform float snowLine;
uniform vec3 snowColour;
uniform vec3 viewPosition;
/*LIGHTING*/
/*NOISE*/
/*MATERIALS*/
void main() {
    vec3 normal = normalize(fragNormal);
    if (!gl_FrontFacing) normal = -normal;
    vec3 up = planet == 1 ? normalize(fragWorld) : vec3(0.0, 1.0, 0.0);
    float px = length(fwidth(fragWorld));
    vec4 m = objectMaterial(fragProgram, fragWorld, fragColour, px);
    vec3 albedo = m.rgb;
    float height = m.a;
    float snow = 0.0;
    if (climateHere()) {
        // The climate's snow (task 222) in place of the fixed snow line: on upward faces where
        // the latitude, height and season lay it, as on the ground below (task 225); leaves and
        // crops tinted by the season, read at the ground under them. A broadleaf crown turns
        // yellow, orange, red and brown in autumn, each tree as its key and its tile pick, and
        // thins to bare twigs; conifers stay green (task 228).
        bool grows = fragProgram == 7 || fragProgram == 8 || fragProgram == 9;
        if (fragProgram == 7 && fragLeaf < 4) {
            float key = fragKey;
            float lum = dot(albedo, vec3(0.3, 0.59, 0.11));
            albedo = climateFoliageTone(albedo, fragSeason, key, 1.0);
            if (fragSeason.r < 1.0) {
                // Bare twigs where the leaves have gone, the last leaves in clusters: a warm umber
                // a little lighter than the leaves, only slightly darker between the twigs, so
                // a bare crown reads as wood and not as charred.
                float cover = fragSeason.r * (0.75 + 0.5 * fract(key * 3.7));
                float n = valueNoise(fragWorld * 6.0);
                float kept = smoothstep(-0.1, 0.1, cover * 1.25 - 0.12 - n);
                float lines = abs(valueNoise(fragWorld * 13.0) - 0.5) * 2.0;
                vec3 twigs = lum * vec3(1.55, 1.08, 0.72) * (0.8 + 0.35 * smoothstep(0.04, 0.4, lines));
                albedo = mix(twigs, albedo, kept);
            }
        } else if (grows && fragProgram != 7) {
            albedo = climateFoliageTone(albedo, fragSeason, 0.5, 0.0);
        } else if (!grows) {
            albedo = climateFoliage(albedo, fragWorld, 0.5, 0.0);
        }
        // The snow material (task 229): soft lumps on the tops of crowns, crops and rocks.
        float lying = climateSnow(grows ? fragBase : fragWorld);
        if (lying > 0.0) {
            float upward = dot(normal, up);
            snow = lying * smoothstep(0.2, 0.55, upward);
            if (snow > 0.0) {
                vec4 layer = snowLying(fragWorld, snow, 0.03 * smoothstep(0.2, 0.9, upward), 0.1, 0.45, px);
                float glint = snowGlint(fragWorld, normalize(viewPosition - fragWorld), toSun, normal, px);
                vec3 white = SNOW_WHITE * layer.rgb + CLIMATE_SNOW_GLINT * glint;
                albedo = mix(albedo, white * snowUnderTint(fragTint), snow);
                height = mix(height, layer.a, snow);
            }
        }
    } else if (hasSnow == 1) {
        float altitude = planet == 1 ? length(fragWorld) - planetRadius : fragWorld.y;
        float wobble = valueNoise(fragWorld * 1.7) - 0.5;
        float cover = smoothstep(snowLine - 0.15, snowLine + 0.15, altitude + wobble * 0.9)
                    * smoothstep(0.2, 0.55, dot(normal, up));
        if (cover > 0.0) {
            vec4 fixedSnow = snowMaterial(fragWorld, snowColour, snowColour * vec3(0.84, 0.89, 0.97), 1.5, px);
            albedo = mix(albedo, fixedSnow.rgb, cover);
        }
    }
    vec3 bumped = patternBump(normal, height, fragWorld);
    if (fragProgram == 18) finalColor = vec4(albedo * fragTint, 1.0);
    else {
        vec3 light = terrainLight(fragWorld, bumped);
        if (snow > 0.0) light = mix(light, climateSnowLight(fragWorld, light, dot(bumped, toSun)), snow);
        finalColor = vec4(albedo * fragTint * light, 1.0);
    }
    // Decided last, so the derivatives above see the whole pixel quad.
    float screen = hash13(vec3(floor(gl_FragCoord.xy), 3.0));
    if (screen > detail || (fragFade < 0.0 ? screen < -1.0 - fragFade : screen >= fragFade)
        || (fragFade > 1.5 && fragProgram == 7 && distance(fragWorld, viewPosition) < fragFade - 1.0)) discard;
}
