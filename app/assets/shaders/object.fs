#version 330
// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
// Baked feature objects up close: the part's program over its baked colour, snow on upward faces
// (the climate's on a planet with one, task 222; else above the snow line), lit and shadowed
// like the ground. The objects fade in and out
// with the material level of detail by a screen-door pattern, and a tree blending between its
// close and near meshes draws each on its own part of the same pattern: a fade f >= 0 keeps the
// pattern values below f, a fade -1 - f those from f up.
in vec3 fragNormal;
in vec3 fragWorld;
in vec3 fragColour;
flat in vec3 fragTint;
flat in int fragProgram;
flat in float fragFade;
flat in vec3 fragBase;
out vec4 finalColor;
uniform float detail;
uniform float planetRadius;
uniform int hasSnow;
uniform float snowLine;
uniform vec3 snowColour;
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
    if (climateHere()) {
        // The climate's snow (task 222) in place of the fixed snow line: on upward faces where
        // the latitude, height and season lay it, as on the ground below (task 225); leaves and
        // crops tinted by the season.
        float leafy = smoothstep(0.015, 0.09, albedo.g - max(albedo.r, albedo.b));
        vec3 dormant = dot(albedo, vec3(0.3, 0.59, 0.11)) * vec3(1.3, 0.95, 0.5);
        albedo = mix(albedo, dormant, leafy * (1.0 - climateGreen(fragWorld)) * 0.5);
        // Leaves, bark and crops take the snow of the ground under them; rock and the rest
        // their own point's, so a mountain's peaks whiten first (task 225).
        bool grows = fragProgram == 7 || fragProgram == 8 || fragProgram == 9;
        float lying = climateSnow(grows ? fragBase : fragWorld);
        if (lying > 0.0) {
            float cover = lying * smoothstep(0.2, 0.55, dot(normal, up));
            vec4 snow = snowMaterial(fragWorld, SNOW_WHITE, SNOW_WHITE * vec3(0.84, 0.89, 0.97), 1.5, px);
            albedo = mix(albedo, snow.rgb * snowUnderTint(fragTint), cover);
        }
    } else if (hasSnow == 1) {
        float altitude = planet == 1 ? length(fragWorld) - planetRadius : fragWorld.y;
        float wobble = valueNoise(fragWorld * 1.7) - 0.5;
        float cover = smoothstep(snowLine - 0.15, snowLine + 0.15, altitude + wobble * 0.9)
                    * smoothstep(0.2, 0.55, dot(normal, up));
        if (cover > 0.0) {
            vec4 snow = snowMaterial(fragWorld, snowColour, snowColour * vec3(0.84, 0.89, 0.97), 1.5, px);
            albedo = mix(albedo, snow.rgb, cover);
        }
    }
    vec3 bumped = patternBump(normal, m.a, fragWorld);
    if (fragProgram == 18) finalColor = vec4(albedo * fragTint, 1.0);
    else finalColor = vec4(albedo * fragTint * terrainLight(fragWorld, bumped), 1.0);
    // Decided last, so the derivatives above see the whole pixel quad.
    float screen = hash13(vec3(floor(gl_FragCoord.xy), 3.0));
    if (screen > detail || (fragFade < 0.0 ? screen < -1.0 - fragFade : screen >= fragFade)) discard;
}
