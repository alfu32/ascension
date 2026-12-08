#version 330
// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
// Composed models: the part's program over its two colours in the model's own frame (so the
// pattern sits still on a turning unit), owner colour on team faces, the baked contact shade,
// lit and shadowed like the terrain objects. A model under construction shows only what lies
// below `reveal` (model units). In a star system (`starLight` = 1) the star at the origin of
// the frame lights it from its own direction, and the ball `starShade` (centre, radius; radius 0
// for none) hides the star from what lies in its shadow; `starFill` lights faces that look up
// off the system's plane, so a ship seen from above reads against black space.
in vec3 fragNormal;
in vec3 fragWorld;
in vec3 fragLocal;
in vec3 fragLocalNormal;
in vec3 fragColour;
in vec3 fragAlt;
in float fragShade;
flat in float fragScale;
flat in vec3 fragTeam;
flat in int fragProgram;
flat in int fragTeamFace;
flat in vec3 fragBase;
out vec4 finalColor;
uniform float reveal;
uniform int starLight;
uniform vec4 starShade;
uniform float starFill;
// Snow a model may carry (task 222): 1 for a building's patches, less for a unit's dusting, 0
// for none.
uniform float snowShare;
uniform vec3 viewPosition;
/*LIGHTING*/
/*NOISE*/
/*MATERIALS*/
vec3 starLighting(vec3 world, vec3 normal) {
    vec3 toStar = normalize(-world);
    float fill = starFill * max(normal.y, 0.0);
    vec3 day = vec3(DAY_AMBIENT + DIRECT * max(dot(normal, toStar), 0.0) + fill);
    float lit = 1.0;
    if (starShade.w > 0.0) {
        vec3 toBall = starShade.xyz - world;
        float along = dot(toBall, toStar);
        float off = length(toBall - toStar * along);
        lit = along > 0.0 ? smoothstep(starShade.w * (1.0 - TERMINATOR), starShade.w * (1.0 + TERMINATOR), off) : 1.0;
    }
    return mix(NIGHT_AMBIENT, day, lit);
}
void main() {
    if (fragLocal.y > reveal) discard;
    vec3 normal = normalize(fragNormal);
    if (!gl_FrontFacing) normal = -normal;
    float px = length(fwidth(fragLocal));
    vec3 a = fragColour;
    vec3 b = fragAlt;
    if (fragTeamFace == 1) {
        // The owner's colour, keeping a little of the material so cloth still reads as cloth.
        a = mix(fragTeam, fragColour, 0.12);
        b = mix(fragTeam * 0.62, fragAlt, 0.12);
    }
    vec4 m = modelMaterial(fragProgram, fragLocal, normalize(fragLocalNormal), a, b, fragScale, px);
    float snow = 0.0;
    if (starLight == 0 && snowShare > 0.0 && fragTeamFace == 0 && fragProgram != 18) {
        // The climate's snow (task 222): a few patches on roofs and ledges of a building (a
        // pattern of its own where it stands), a light dusting on a unit; never on the owner's
        // colour; by the latitude, height and season and the face's slope, never by its light.
        float lying = climateSnow(fragBase);
        if (lying > 0.0) {
            float upward = dot(normal, normalize(fragWorld));
            float facing = smoothstep(0.45, 0.85, upward);
            // Mostly the finer pattern, so every roof gets its own few patches: about a seventh
            // of a roof on average and under a third on all but the rarest roof.
            float patches = valueNoise(fragWorld * 2.1) * 0.35 + valueNoise(fragWorld * 6.3) * 0.65;
            float dust = smoothstep(0.35, 0.75, valueNoise(fragLocal * 9.0));
            float cover = snowShare >= 1.0 ? smoothstep(0.62, 0.68, patches) : snowShare * dust;
            snow = lying * facing * cover;
            // The snow material (task 229): a patch's edge is crisp, its body rounds up over a
            // wider band inside it (a little raised just inside the edge), thicker on flat tops
            // than on a roof's slope; a unit's dusting is barely raised.
            if (snow > 0.0) {
                float body = snowShare >= 1.0 ? smoothstep(0.62, 0.75, patches) : dust;
                float depth = (snowShare >= 1.0 ? 0.05 : 0.008)
                            * (0.4 + 0.6 * smoothstep(0.55, 0.95, upward));
                vec4 layer = snowLying(fragWorld, body, depth, 0.08, 0.45, px);
                float glint = snowGlint(fragWorld, normalize(viewPosition - fragWorld), toSun, normal, px);
                m = mix(m, vec4(SNOW_WHITE * layer.rgb + CLIMATE_SNOW_GLINT * glint, layer.a), snow);
            }
        }
    }
    if (fragProgram == 18) {
        finalColor = vec4(m.rgb, 1.0);
        return;
    }
    vec3 bumped = patternBump(normal, m.a, fragWorld);
    vec3 light = starLight == 1 ? starLighting(fragWorld, bumped) : terrainLight(fragWorld, bumped);
    if (snow > 0.0) light = mix(light, climateSnowLight(fragWorld, light, dot(bumped, toSun)), snow);
    finalColor = vec4(m.rgb * fragShade * light, 1.0);
}
