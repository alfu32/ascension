// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The GPU side of the climate (task 222): each baked body's fixed fields in three float
//! textures; a per-frame fragment pass that writes the climate state of the bodies in view into
//! two float targets on the same grid; the cloud layer (a sphere shell read from the state) at
//! every zoom; the winter lights as soft points, one instanced draw. The world's own programs
//! (ground, sea, features, models, grass, stains) read the loaded planet's state through the
//! GLSL of [`glsl_climate`]: seasonal snow, the vegetation's tone, the autumn's leaves and the
//! clouds' shadows.

use std::collections::BTreeMap;

use raylib::prelude::{RaylibShaderModeExt, RaylibTexture2D};
use rom_climate::Baked;

use super::*;
use crate::climate::{ClimateSettings, WinterLight};
use crate::features::trees;

/// Texture unit of the loaded planet's climate state (cloud, precipitation, temperature, snow)
/// while the world is drawn.
pub(super) const STATE_SLOT: i32 = 8;
/// Texture unit of its second state target (green, storm, aridity, rain).
pub(super) const TONE_SLOT: i32 = 9;
/// Texture unit of its snow field (task 225: blurred margin, its slopes, the smoothed ground
/// height) while the world is drawn.
pub(super) const SNOW_FIELD_SLOT: i32 = 10;
/// Texture unit of its snow line's border noise while the world is drawn (task 225).
pub(super) const SNOW_NOISE_SLOT: i32 = 11;
/// Texture unit of its leaf state (task 228: crowns in leaf, the leaves' turn, the leaves on the
/// ground and their age) while the world is drawn. Units 12 to 15 are the extension's.
pub(super) const LEAF_SLOT: i32 = 4;
/// Texture units of the fixed fields while the state pass draws.
const FIELD_SLOTS: [i32; 3] = [5, 6, 7];

/// Height of the cloud layer above sea level, as a share of the planet's radius, and at least
/// [`CLOUD_HEIGHT_MIN`] tiles: above the relief (5 tiles) and the tallest buildings.
pub(crate) const CLOUD_HEIGHT_SHARE: f32 = 0.045;
/// See [`CLOUD_HEIGHT_SHARE`], tiles.
pub(crate) const CLOUD_HEIGHT_MIN: f32 = 6.0;
/// How much of the light that represents the sun a full cloud takes from the ground below.
const CLOUD_SHADOW: f32 = 0.55;
/// Seconds over which a planet's climate fades in once its first state is drawn.
const FADE_SECONDS: f32 = 1.5;
/// Ticks of simulation time after which the climate state is drawn again: the weather moves
/// about a third of a texel of the finest grid a game second, so half a second is not seen.
const STATE_TICKS: f64 = 10.0;
/// The change of the share of the year shown after which it is drawn again (a held season
/// moved by the settings, a jump of the clock).
const STATE_YEAR: f32 = 2e-4;
/// Tiles from the eye beyond which no winter lights are drawn.
pub(super) const LIGHTS_DISTANCE: f32 = 75.0;
/// The most winter lights drawn in one frame.
const MOST_LIGHTS: usize = 24_000;

/// The cloud layer's height above sea level on a planet of `radius` tiles.
pub(crate) fn cloud_height(radius: f32) -> f32 {
    (radius * CLOUD_HEIGHT_SHARE).max(CLOUD_HEIGHT_MIN)
}

/// How opaque the cloud layer is drawn round the loaded planet with the eye `altitude` tiles
/// above sea level, the layer `height` tiles up and the planet `radius` tiles round: full seen
/// from below (in the sky of the street view), gone while the eye passes through it and over the
/// play, a thin veil from high above, nearly full from orbit.
pub(crate) fn layer_opacity(altitude: f32, height: f32, radius: f32) -> f32 {
    if altitude < height {
        return 1.0 - smooth(0.6 * height, 0.95 * height, altitude);
    }
    let lo = (3.0 * height).max(VEIL_FROM);
    let hi = (8.0 * height).max(1.6 * lo);
    smooth(lo, hi, altitude) * (0.3 + 0.55 * smooth(0.6 * radius, 2.0 * radius, altitude))
}

/// The eye's height (tiles) below which the cloud layer is never drawn from above: the home
/// view (48 tiles away) and every zoom of play keep the ground clear.
const VEIL_FROM: f32 = 60.0;

/// GLSL's `smoothstep`.
fn smooth(lo: f32, hi: f32, x: f32) -> f32 {
    rom_climate::smoothstep(lo, hi, x)
}

/// The snow line's border (task 225): half-width of its blurred margin, tiles from the line. Snow
/// thins from full to none over twice this.
pub(crate) const SNOW_BLUR: f32 = 2.5;
/// How far the border noise moves the snow line, tiles per unit of noise (its standard deviation
/// is about a half): the lobes' depth where the climate alone sets the line; on a mountainside,
/// where the height sets it, the line moves that much less as the height changes faster.
pub(crate) const SNOW_SWAY: f32 = 8.0;
/// The largest the border noise gets (it stays under this, test below).
pub(crate) const SNOW_NOISE_MOST: f32 = 2.4;
/// Beyond this many tiles from the line (before the noise) a point is plainly snowy or bare and
/// the noise is not read.
pub(crate) const SNOW_REACH: f32 = SNOW_BLUR + SNOW_SWAY * SNOW_NOISE_MOST;
/// The shortest distance between two taps of the snow field, tiles (the columns of the climate
/// grid close up towards the poles).
pub(crate) const SNOW_TAP_LEAST: f32 = 0.25;
/// Texels of the border noise's texture per texel of the climate grid, each way.
pub(crate) const SNOW_NOISE_TEXELS: usize = 2;
/// The least slope of the margin taken, kelvin a tile: where the climate barely changes over the
/// land, the line is placed in kelvin, not in tiles, and wanders more.
pub(crate) const SNOW_SLOPE: f32 = 0.5;
/// Tiles of height a point may stand above the smoothed ground before the rest counts at the lapse
/// rate, as a peak's own height: the peaks of a range whiten before the range's smoothed height
/// does, while the stepped heights of plains and hills stay below it and never show in the line.
pub(crate) const SNOW_PEAK_FROM: f32 = 0.35;
/// Lattice spacing of the border noise's largest lobes, tiles on the sea-level sphere.
pub(crate) const SNOW_LOBE: f32 = 36.0;
/// How far the domain warp moves the border noise's input, in lattice spacings: the lobes'
/// flowing, folded shapes.
pub(crate) const SNOW_WARP: f32 = 0.9;
/// Ratio of the border noise's successive octaves' frequencies (not a whole number, so their
/// lattices never line up).
pub(crate) const SNOW_LACUNARITY: f32 = 2.17;

/// The snow's light (task 229), as factors on its colour: the sky's light alone by day (a cool
/// blue-white in shade), what a high light adds on top facing it, and what a low one adds (warmer).
pub(crate) const SNOW_SKY: [f32; 3] = [0.57, 0.66, 0.83];
/// See [`SNOW_SKY`].
pub(crate) const SNOW_SUN: [f32; 3] = [0.52, 0.45, 0.28];
/// See [`SNOW_SKY`].
pub(crate) const SNOW_SUN_LOW: [f32; 3] = [0.62, 0.42, 0.28];
/// The most the snow's light reaches: lit snow stays short of white.
pub(crate) const SNOW_MOST: f32 = 0.99;
/// How far past the terminator the light wraps round snow (as a cosine): its soft, a little
/// translucent surface.
pub(crate) const SNOW_WRAP: f32 = 0.4;
/// What a glint adds to the snow's colour (before its light).
pub(crate) const SNOW_GLINT: f32 = 0.4;
/// How much of the sky's light on snow is left as the light reaches the horizon: the sky dims at
/// dusk.
pub(crate) const SNOW_DUSK: f32 = 0.65;

/// Temperature (°C at the ground) below which a broadleaf tree's leaves start to turn as the year
/// cools (task 228), at most a kelvin under the place's warmest.
pub(crate) const LEAF_TURN_FROM: f32 = 14.0;
/// Temperature by which they have fallen, at most 6 K under [`LEAF_TURN_FROM`].
pub(crate) const LEAF_TURN_BARE: f32 = 2.0;
/// Temperature from which new leaves come out as the year warms (or the coldest, if warmer).
pub(crate) const LEAF_BUD_FROM: f32 = 5.0;
/// Temperature by which the trees are in full leaf (at least 2 K above where they started).
pub(crate) const LEAF_BUD_FULL: f32 = 11.0;
/// How far below summer green the turn of new leaves starts: their fresh, light green.
pub(crate) const LEAF_FRESH: f32 = 0.6;
/// How much earlier or later than its neighbours a tree turns, as a share of the turn.
pub(crate) const LEAF_SPREAD: f32 = 0.35;

/// The world programs' climate reading (inserted with the lighting): the loaded planet's state
/// textures, whether they hold anything (`climateOn`, only on a planet), the planet's sea-level
/// radius and its cloud layer's, and the clouds' shadow. `climateSnow` is the snow lying at a
/// point by its latitude, the smoothed height of the ground there and the season, its border
/// broken into flowing lobes by domain-warped gradient noise and blurred (never by its light);
/// `climateGreen` the vegetation's green there; `cloudShade` the share of the direct light the
/// clouds leave a point. The leaves (task 228): `climateLeafState` the state of the leaves at a
/// point, `climateBroadleaf` the share of broadleaf trees in a wood there, `climateAutumn` the
/// autumn colour a key picks, `climateFoliage` the season's tone of leaves, grass and ground
/// plants (one function for trees, grass and ground) and `climateLitter` fallen leaves. Snow's
/// look (task 229): `climateSnowLight` the light snow takes, with the material library's
/// `snowLying` and `snowGlint`.
pub(crate) fn glsl_climate() -> String {
    format!(
        r#"
uniform sampler2D climateState;
uniform sampler2D climateTone;
uniform sampler2D climateSnowField;
uniform sampler2D climateSnowNoise;
uniform sampler2D climateLeaf;
uniform int climateOn;
uniform float climateFade;
uniform float climateRadius;
uniform float climateCloud;
uniform float climateShadow;
const float CLIMATE_LAPSE = {lapse:.4};
const float CLIMATE_CLOUD_SOFT = {cloud:.4};
const float CLIMATE_SNOW_BLUR = {blur:.4};
const float CLIMATE_SNOW_SWAY = {sway:.4};
const float CLIMATE_SNOW_REACH = {reach:.4};
const float CLIMATE_SNOW_SLOPE = {slope:.4};
const float CLIMATE_SNOW_PEAK_FROM = {peak_from:.4};
const float CLIMATE_LEAF_FRESH = {fresh:.4};
const float CLIMATE_LEAF_SPREAD = {spread:.4};
const float CLIMATE_RELIEF = {relief:.4};
const vec3 SNOW_WHITE = vec3(0.93, 0.95, 0.99);
const vec3 CLIMATE_SNOW_SKY = vec3({sky0:.4}, {sky1:.4}, {sky2:.4});
const vec3 CLIMATE_SNOW_SUN = vec3({sun0:.4}, {sun1:.4}, {sun2:.4});
const vec3 CLIMATE_SNOW_SUN_LOW = vec3({low0:.4}, {low1:.4}, {low2:.4});
const float CLIMATE_SNOW_MOST = {most:.4};
const float CLIMATE_SNOW_WRAP = {wrap:.4};
const float CLIMATE_SNOW_GLINT = {glint:.4};
const float CLIMATE_SNOW_DUSK = {dusk:.4};
const vec3 CLIMATE_NIGHT = vec3({night0:.4}, {night1:.4}, {night2:.4});
const float CLIMATE_DAY_AMBIENT = {day_ambient:.4};
const float CLIMATE_DIRECT = {direct:.4};
const float CLIMATE_TERMINATOR = {terminator:.4};
vec2 climateUv(vec3 d) {{
    d = normalize(d);
    return vec2(atan(d.z, d.x) * 0.159154943 + 0.5, acos(clamp(d.y, -1.0, 1.0)) * 0.318309886);
}}
// The territory's tint and the fog of war on snow: the darkening whole, the colour faint (a
// white ground shows a tint far more than grass does). Multiply snow by this where the program
// multiplies the albedo by `tint` afterwards.
vec3 snowUnderTint(vec3 tint) {{
    vec3 grey = vec3(dot(tint, vec3(0.299, 0.587, 0.114)));
    return mix(grey, tint, 0.25) / max(tint, vec3(0.02));
}}
bool climateHere() {{
    return climateOn == 1 && planet == 1;
}}
// The snow lying on the ground at a point (0 to 1); give a tree, a crop or a building the point
// on the ground under it, so they agree with the ground. The snow field (climate pass, stage 2)
// holds per texel the margin at the smoothed ground height blurred over the neighbouring texels,
// its slopes and that height: the margin over the slope is about the tiles from the line. What a
// peak stands above the smoothed ground adds at the lapse rate. The border noise (baked once a
// planet) moves the line into lobes, less where the height sets it, and the edge is blurred.
float climateSnow(vec3 world) {{
    if (!climateHere()) return 0.0;
    vec2 uv = climateUv(world);
    vec4 field = texture(climateSnowField, uv);
    float slope = max(field.g, CLIMATE_SNOW_SLOPE) + field.b;
    float above = length(world) - climateRadius - field.a;
    float tiles = (field.r + CLIMATE_LAPSE * max(above - CLIMATE_SNOW_PEAK_FROM, 0.0)) / slope;
    if (abs(tiles) > CLIMATE_SNOW_REACH) return tiles > 0.0 ? climateFade : 0.0;
    float sway = CLIMATE_SNOW_SWAY * max(field.g, CLIMATE_SNOW_SLOPE) / slope;
    float noise = texture(climateSnowNoise, uv).r;
    return climateFade * smoothstep(-CLIMATE_SNOW_BLUR, CLIMATE_SNOW_BLUR, tiles + sway * noise);
}}
// The snow's light (task 229): how snow takes the light, given `light`, the program's
// terrainLight for the snow's own normal, whose cosine with the light is `sunCos`. The direct
// light it carries (after shadow and cloud) is taken back out of `light`; snow takes it as a soft
// surface does, wrapping a little past the terminator, warm from a high light and warmer from a
// low one, while the sky alone leaves it a cool blue-white in shade (dimmer at dusk); at night it
// is the ground's night light. Never quite white. Multiply the snow's colour (SNOW_WHITE times
// snowLying's tone, plus CLIMATE_SNOW_GLINT times snowGlint) by the result in place of `light`;
// where snow covers part of a pixel, mix the two lights by the cover.
vec3 climateSnowLight(vec3 world, vec3 light, float sunCos) {{
    float high = planet == 1 ? dot(normalize(world), toSun) : 1.0;
    float day = smoothstep(-CLIMATE_TERMINATOR, CLIMATE_TERMINATOR, high);
    float direct = day > 0.01
        ? clamp(((light.g - CLIMATE_NIGHT.g * (1.0 - day)) / day - CLIMATE_DAY_AMBIENT) / CLIMATE_DIRECT, 0.0, 1.0)
        : 0.0;
    float reach = mix(1.0, clamp(direct / max(sunCos, 1e-3), 0.0, 1.0), smoothstep(0.0, 0.12, sunCos));
    float soft = clamp((sunCos + CLIMATE_SNOW_WRAP) / (1.0 + CLIMATE_SNOW_WRAP), 0.0, 1.0) * reach;
    vec3 sun = mix(CLIMATE_SNOW_SUN_LOW, CLIMATE_SNOW_SUN, smoothstep(0.05, 0.4, high));
    vec3 sky = CLIMATE_SNOW_SKY * mix(CLIMATE_SNOW_DUSK, 1.0, smoothstep(0.0, 0.35, high));
    return mix(CLIMATE_NIGHT, min(sky + sun * soft, vec3(CLIMATE_SNOW_MOST)), day);
}}
float climateGreen(vec3 world) {{
    if (!climateHere()) return 1.0;
    return mix(1.0, texture(climateTone, climateUv(world)).r, climateFade);
}}
// The leaves at a point (task 228; the climate pass's stage 4): how much of a broadleaf crown is
// in leaf, their turn (below 0 fresh green, 0 summer, about 0.5 yellow, orange and red, 1
// brown), the leaves lying on the ground, and the vegetation's green (as `climateGreen`).
vec4 climateLeafState(vec3 world) {{
    const vec4 SUMMER = vec4(1.0, 0.0, 0.0, 1.0);
    if (!climateHere()) return SUMMER;
    return mix(SUMMER, texture(climateLeaf, climateUv(world)), climateFade);
}}
// The share of broadleaf trees in a wood at a point: none near the poles or high up, all in the
// lowlands of the tropics (the forests' own share of conifers, task 204).
float climateBroadleaf(vec3 world) {{
    float latitude = degrees(asin(min(abs(normalize(world).y), 1.0)));
    float byLatitude = {conifer_low:.4} * smoothstep({conifer_lat0:.4}, {conifer_lat1:.4}, latitude)
                     + {conifer_high:.4} * smoothstep({conifer_lat1:.4}, {conifer_lat2:.4}, latitude);
    float above = length(world) - climateRadius;
    float byHeight = smoothstep({conifer_h0:.4} * CLIMATE_RELIEF, {conifer_h1:.4} * CLIMATE_RELIEF, above);
    return (1.0 - byLatitude) * (1.0 - byHeight);
}}
// The autumn colour `key` (0 to 1) picks, relative to a summer leaf's brightness: golden yellow,
// orange, red or russet, each shading into the next.
vec3 climateAutumn(float key) {{
    float k = fract(key) * 4.0;
    float f = smoothstep(0.55, 1.0, fract(k));
    vec3 a, b;
    if (k < 1.0) {{ a = vec3(2.45, 1.85, 0.32); b = vec3(2.55, 1.2, 0.22); }}
    else if (k < 2.0) {{ a = vec3(2.55, 1.2, 0.22); b = vec3(2.1, 0.42, 0.2); }}
    else if (k < 3.0) {{ a = vec3(2.1, 0.42, 0.2); b = vec3(1.9, 1.0, 0.34); }}
    else {{ a = vec3(1.9, 1.0, 0.34); b = vec3(2.45, 1.85, 0.32); }}
    return mix(a, b, f);
}}
// The season's tone of leaves, grass and ground plants of summer colour `albedo` whose climate is
// read at `place` (a tree's or crop's point on the ground): fresh green in spring, yellowing,
// then (a broadleaf crown, `crown` 1) yellow, orange and red as `key` picks and brown, or (grass
// and ground plants, `crown` 0) straw and brown; dried or dormant as `climateGreen` says. A
// crown's `key` also turns it a little earlier or later than its neighbours; on grass and the
// ground (`key` a slow noise of the place) it mottles them in patches: some turn sooner, some
// stay greener, some dry more, and some take a russet-red tint in autumn. Only the green share of
// the colour changes. `climateFoliageTone` is the same from the leaves' state already
// read (`climateLeafState`).
vec3 climateFoliageTone(vec3 albedo, vec4 leaf, float key, float crown) {{
    float leafy = smoothstep(0.015, 0.09, albedo.g - max(albedo.r, albedo.b));
    if (leafy <= 0.0) return albedo;
    float lum = dot(albedo, vec3(0.3, 0.59, 0.11));
    float jitter = mix(key - 0.5, fract(key * 7.31) - 0.5, crown);
    float turn = leaf.g + CLIMATE_LEAF_SPREAD * jitter * min(abs(leaf.g) * 4.0, 1.0);
    vec3 fresh = albedo * vec3(1.1, 1.18, 0.72) + vec3(0.02, 0.035, 0.0);
    vec3 tone = mix(albedo, fresh, clamp(-turn / CLIMATE_LEAF_FRESH, 0.0, 1.0));
    tone = mix(tone, lum * vec3(1.35, 1.3, 0.45), 0.8 * smoothstep(0.0, 0.3, turn));
    float red = max(crown, 0.4 * smoothstep(0.55, 0.85, key));
    vec3 ripe = mix(lum * vec3(1.32, 1.2, 0.72), lum * climateAutumn(key), red);
    tone = mix(tone, ripe, smoothstep(0.2, 0.5, turn));
    vec3 brown = mix(lum * vec3(1.22, 1.02, 0.76), lum * vec3(1.4, 0.95, 0.6), crown);
    tone = mix(tone, brown, smoothstep(0.7, 1.0, turn) * mix(0.6, 0.9, crown));
    // The dry season and the cold (task 222); on a crown only what the autumn does not show.
    vec3 dormant = lum * mix(mix(vec3(1.08, 1.02, 0.66), vec3(1.36, 0.97, 0.54), key), vec3(1.22, 1.0, 0.6), crown);
    float dry = (1.0 - leaf.a) * 0.55 * (1.0 - crown * clamp(turn, 0.0, 1.0)) * (1.0 + 0.8 * (1.0 - crown) * (key - 0.5));
    return mix(albedo, mix(tone, dormant, dry), leafy);
}}
vec3 climateFoliage(vec3 albedo, vec3 place, float key, float crown) {{
    if (!climateHere() || albedo.g - max(albedo.r, albedo.b) <= 0.015) return albedo;
    return climateFoliageTone(albedo, climateLeafState(place), key, crown);
}}
// Fallen leaves of autumn colour `key` while the leaves' turn is `turn`: their colours in
// autumn, browning as the trees go bare and brown through the winter and spring.
vec3 climateLitter(float key, float turn) {{
    float age = turn < 0.0 ? 1.0 : smoothstep(0.7, 1.0, turn);
    return mix(mix(0.2 * climateAutumn(key), vec3(0.3, 0.2, 0.11), 0.3), vec3(0.27, 0.19, 0.12), 0.85 * age);
}}
float cloudShade(vec3 world) {{
    if (!climateHere() || climateShadow <= 0.0) return 1.0;
    float b = dot(world, toSun);
    float c = dot(world, world) - climateCloud * climateCloud;
    float disc = b * b - c;
    if (disc < 0.0) return 1.0;
    vec3 through = world + toSun * (sqrt(disc) - b);
    float margin = texture(climateState, climateUv(through)).r;
    return 1.0 - climateShadow * climateFade * smoothstep(-CLIMATE_CLOUD_SOFT, CLIMATE_CLOUD_SOFT, margin);
}}
"#,
        lapse = rom_climate::LAPSE,
        cloud = rom_climate::CLOUD_SOFT,
        blur = SNOW_BLUR,
        sway = SNOW_SWAY,
        reach = SNOW_REACH,
        slope = SNOW_SLOPE,
        peak_from = SNOW_PEAK_FROM,
        fresh = LEAF_FRESH,
        spread = LEAF_SPREAD,
        relief = crate::terrain::RELIEF,
        sky0 = SNOW_SKY[0],
        sky1 = SNOW_SKY[1],
        sky2 = SNOW_SKY[2],
        sun0 = SNOW_SUN[0],
        sun1 = SNOW_SUN[1],
        sun2 = SNOW_SUN[2],
        low0 = SNOW_SUN_LOW[0],
        low1 = SNOW_SUN_LOW[1],
        low2 = SNOW_SUN_LOW[2],
        most = SNOW_MOST,
        wrap = SNOW_WRAP,
        glint = SNOW_GLINT,
        dusk = SNOW_DUSK,
        night0 = crate::sun::NIGHT_AMBIENT[0],
        night1 = crate::sun::NIGHT_AMBIENT[1],
        night2 = crate::sun::NIGHT_AMBIENT[2],
        day_ambient = crate::sun::DAY_AMBIENT,
        direct = crate::sun::DIRECT,
        terminator = crate::sun::TERMINATOR,
        conifer_low = trees::CONIFER_LOW,
        conifer_high = 1.0 - trees::CONIFER_LOW,
        conifer_lat0 = trees::CONIFER_LATITUDES[0],
        conifer_lat1 = trees::CONIFER_LATITUDES[1],
        conifer_lat2 = trees::CONIFER_LATITUDES[2],
        conifer_h0 = trees::CONIFER_HEIGHTS[0],
        conifer_h1 = trees::CONIFER_HEIGHTS[1],
    )
}

/// The border noise of the snow line (task 225) for the climate pass: gradient noise and its
/// domain-warped fBm, drawn once a planet into the noise texture.
const BORDER_NOISE: &str = r#"
// A 3D integer hash (Jarzynski and Olano 2020, pcg3d).
uvec3 climateHash(uvec3 v) {
    v = v * 1664525u + 1013904223u;
    v.x += v.y * v.z; v.y += v.z * v.x; v.z += v.x * v.y;
    v ^= v >> 16u;
    v.x += v.y * v.z; v.y += v.z * v.x; v.z += v.x * v.y;
    return v;
}
vec3 climateGradient(uint h) {
    return vec3(uvec3(h, h >> 10u, h >> 20u) & 1023u) * (2.0 / 1023.0) - 1.0;
}
// Three independent gradient (Perlin-style) noises at `p` on one lattice, each with a standard
// deviation of about a half: one hash a corner, its three words three gradients.
vec3 climateNoise(vec3 p) {
    vec3 i = floor(p);
    vec3 f = p - i;
    vec3 u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    uvec3 c = uvec3(ivec3(i) + 32768);
    vec3 sum = vec3(0.0);
    for (int k = 0; k < 8; ++k) {
        uvec3 o = uvec3(k & 1, (k >> 1) & 1, k >> 2);
        uvec3 h = climateHash(c + o);
        vec3 d = f - vec3(o);
        vec3 w = mix(1.0 - u, u, vec3(o));
        sum += w.x * w.y * w.z
             * vec3(dot(climateGradient(h.x), d), dot(climateGradient(h.y), d), dot(climateGradient(h.z), d));
    }
    return sum * 2.6;
}
// The border noise at the unit direction `dir`, fixed on the planet: four octaves of gradient
// noise whose input is warped by two more (a lava lamp's lobes); standard deviation a half.
float climateBorder(vec3 dir) {
    vec3 p = dir * (radius / SNOW_LOBE);
    vec3 warp = (climateNoise(p * 0.7) + 0.5 * climateNoise(p * 1.9 + vec3(3.1, 7.7, 1.3))) * 0.894;
    vec3 q = p + SNOW_WARP * warp;
    float sum = 0.0, amplitude = 1.0;
    for (int octave = 0; octave < 4; ++octave) {
        sum += amplitude * climateNoise(q).x;
        q = q * SNOW_LACUNARITY + vec3(5.3, 1.7, 9.1);
        amplitude *= 0.5;
    }
    return sum * 0.868;
}
"#;

/// The constants of the climate pass (`climate.fs`), from `rom-climate` and the snow line's
/// border, and the border noise.
fn pass_constants() -> String {
    use rom_climate as c;
    let floats = [
        ("LAPSE", c::LAPSE),
        ("RAIN_BASE", c::RAIN_BASE),
        ("RAIN_ITCZ", c::RAIN_ITCZ),
        ("ITCZ_WIDTH", c::ITCZ_WIDTH),
        ("DRY_LAT", c::DRY_LAT),
        ("DRY_WIDTH", c::DRY_WIDTH),
        ("DRY_DEPTH", c::DRY_DEPTH),
        ("TRACK_LAT", c::TRACK_LAT),
        ("TRACK_SHIFT", c::TRACK_SHIFT),
        ("TRACK_WIDTH", c::TRACK_WIDTH),
        ("TRACK_RAIN", c::TRACK_RAIN),
        ("TRACK_SUMMER", c::TRACK_SUMMER),
        ("RAIN_MOST", c::RAIN_MOST),
        ("CLOUD_BASE", c::CLOUD_BASE),
        ("CLOUD_PER_RAIN", c::CLOUD_PER_RAIN),
        ("CLOUD_MOST", c::CLOUD_MOST),
        ("STORM_SHARE", c::STORM_SHARE),
        ("NOISE_ROWS_DEG", c::NOISE_ROWS_DEG),
        ("SNOW_LOBE", SNOW_LOBE),
        ("SNOW_WARP", SNOW_WARP),
        ("SNOW_LACUNARITY", SNOW_LACUNARITY),
        ("SNOW_TAP_LEAST", SNOW_TAP_LEAST),
        ("LEAF_TURN_FROM", LEAF_TURN_FROM),
        ("LEAF_TURN_BARE", LEAF_TURN_BARE),
        ("LEAF_BUD_FROM", LEAF_BUD_FROM),
        ("LEAF_BUD_FULL", LEAF_BUD_FULL),
        ("LEAF_FRESH", LEAF_FRESH),
    ];
    let mut out = String::new();
    for (name, value) in floats {
        out.push_str(&format!("const float {name} = {value:?};\n"));
    }
    out.push_str(BORDER_NOISE);
    out
}

const PASS_VS: &str = "#version 330
in vec3 vertexPosition;
uniform mat4 mvp;
void main() {
    gl_Position = mvp * vec4(vertexPosition, 1.0);
}
";
const PASS_FS: &str = include_str!("../../../../assets/shaders/climate.fs");
const CLOUDS_VS: &str = include_str!("../../../../assets/shaders/clouds.vs");
const CLOUDS_FS: &str = include_str!("../../../../assets/shaders/clouds.fs");
const LIGHTS_VS: &str = include_str!("../../../../assets/shaders/lights.vs");
const LIGHTS_FS: &str = include_str!("../../../../assets/shaders/lights.fs");

/// The climate pass's fragment source, its constants filled in.
pub(super) fn pass_fs() -> String {
    PASS_FS.replace("/*CONSTANTS*/", &pass_constants())
}

/// A climate on the GPU: its fixed fields, and its state as last drawn.
struct BodyGpu {
    baked: Arc<Baked>,
    fields: [raylib::prelude::Texture2D; 3],
    /// The climate state, the tone, the snow field and the leaves (stages 0, 1, 2 and 4 of the
    /// pass).
    state: [RenderTexture2D; 4],
    /// The snow line's border noise (stage 3), and whether it is drawn.
    noise: RenderTexture2D,
    noise_drawn: bool,
    /// When its state was last drawn: the render tick, and the year shown.
    drawn: Option<(f64, f32)>,
    /// Seconds of the render clock when its first state was drawn.
    first: Option<f32>,
    /// The rain belt's mean chance over the year at each row's latitude.
    mean_rain: Vec<f32>,
}

/// The pass's stage drawing each state target: the state, the tone, the snow field, the leaves.
const STATE_STAGES: [i32; 4] = [0, 1, 2, 4];
/// The pass's stage drawing the snow line's border noise, once a planet.
const NOISE_STAGE: i32 = 3;

/// The most rows of a climate grid the pass takes (`meanRainRows` in `climate.fs`).
const MOST_ROWS: usize = 256;

/// GPU time of the climate pass, measured with GL timer queries when the environment variable
/// `ROM_CLIMATE_TIMING` is set (for the performance notes); without it no GL call is made.
struct PassTimer {
    begin: unsafe extern "system" fn(u32, u32),
    end: unsafe extern "system" fn(u32),
    result: unsafe extern "system" fn(u32, u32, *mut u64),
    queries: [u32; 2],
    /// Whether each query holds a measurement not yet read.
    pending: [bool; 2],
    next: usize,
    total_ns: u64,
    count: u32,
}

/// `GL_TIME_ELAPSED`.
const GL_TIME_ELAPSED: u32 = 0x88BF;
/// `GL_QUERY_RESULT`.
const GL_QUERY_RESULT: u32 = 0x8866;
/// Passes measured between two lines of the climate pass's GPU time.
const TIMED_PASSES: u32 = 20;

impl PassTimer {
    /// The timer, when `ROM_CLIMATE_TIMING` asks for it and the context has timer queries.
    fn from_environment() -> Option<Self> {
        std::env::var_os("ROM_CLIMATE_TIMING")?;
        let find = |name: &std::ffi::CStr| {
            // SAFETY: raylib's GL context is current on this (the render) thread and `name` is
            // NUL-terminated.
            let address = unsafe { raylib::ffi::rlGetProcAddress(name.as_ptr()) };
            (!address.is_null()).then_some(address)
        };
        let (gen_queries, begin, end, result) = (
            find(c"glGenQueries")?,
            find(c"glBeginQuery")?,
            find(c"glEndQuery")?,
            find(c"glGetQueryObjectui64v")?,
        );
        // SAFETY: each address is the GL 3.3 entry point of that name, whose C signature is the
        // one it is turned into.
        unsafe {
            let gen_queries: unsafe extern "system" fn(i32, *mut u32) =
                std::mem::transmute(gen_queries);
            let mut queries = [0_u32; 2];
            gen_queries(2, queries.as_mut_ptr());
            Some(Self {
                begin: std::mem::transmute::<
                    *mut std::ffi::c_void,
                    unsafe extern "system" fn(u32, u32),
                >(begin),
                end: std::mem::transmute::<*mut std::ffi::c_void, unsafe extern "system" fn(u32)>(
                    end,
                ),
                result: std::mem::transmute::<
                    *mut std::ffi::c_void,
                    unsafe extern "system" fn(u32, u32, *mut u64),
                >(result),
                queries,
                pending: [false; 2],
                next: 0,
                total_ns: 0,
                count: 0,
            })
        }
    }

    /// Starts measuring, first reading the measurement two passes old; `true` when it printed
    /// a line.
    fn start(&mut self) -> bool {
        let mut printed = false;
        let k = self.next;
        if self.pending[k] {
            let mut ns = 0_u64;
            // SAFETY: render thread; the query ended two passes ago, so its result is ready or
            // nearly so.
            unsafe { (self.result)(self.queries[k], GL_QUERY_RESULT, &mut ns) };
            self.pending[k] = false;
            self.total_ns += ns;
            self.count += 1;
            if self.count == TIMED_PASSES {
                eprintln!(
                    "climate-pass passes={} gpu_ms_avg={:.4}",
                    self.count,
                    self.total_ns as f64 / f64::from(self.count) / 1e6
                );
                (self.total_ns, self.count) = (0, 0);
                printed = true;
            }
        }
        // SAFETY: render thread with no other time query running.
        unsafe { (self.begin)(GL_TIME_ELAPSED, self.queries[k]) };
        printed
    }

    /// Stops measuring.
    fn stop(&mut self) {
        // SAFETY: render thread; ends the query `start` began.
        unsafe { (self.end)(GL_TIME_ELAPSED) };
        self.pending[self.next] = true;
        self.next = 1 - self.next;
    }
}

/// The climate's GPU objects. Created, used and dropped on the render thread.
pub(super) struct ClimateGpu {
    pass: Shader,
    shell: Shader,
    shell_material: WeakMaterial,
    sphere: Mesh,
    lights_shader: Shader,
    lights_material: WeakMaterial,
    quad: Mesh,
    bodies: BTreeMap<u32, BodyGpu>,
    timer: Option<PassTimer>,
    /// This frame's winter lights, for the extension and the draw.
    pub(super) lights: Vec<WinterLight>,
    /// This frame's finished buildings near the eye, those in a city, those chosen to wear
    /// lights and those in their winter (printed with the pass's GPU time).
    pub(super) light_stats: [usize; 4],
    light_instances: Vec<Matrix>,
}

/// Uploads one RGBA float image as a texture, filtered, repeating east to west and clamped at
/// the poles.
fn field_texture(
    thread: &RaylibThread,
    texels: &mut [[f32; 4]],
    width: usize,
    height: usize,
) -> Option<raylib::prelude::Texture2D> {
    let image = raylib::ffi::Image {
        data: texels.as_mut_ptr().cast(),
        width: width as i32,
        height: height as i32,
        mipmaps: 1,
        format: raylib::consts::PixelFormat::PIXELFORMAT_UNCOMPRESSED_R32G32B32A32 as i32,
    };
    // SAFETY: render thread with an active GL context; `image` points at `texels`, which holds
    // exactly width × height RGBA float texels and outlives the call, and raylib only reads it.
    // The texture it returns is owned by the wrapper, which unloads it on drop.
    let texture =
        unsafe { raylib::prelude::Texture2D::from_raw(raylib::ffi::LoadTextureFromImage(image)) };
    if texture.id == 0 {
        return None;
    }
    texture.set_texture_filter(
        thread,
        raylib::consts::TextureFilter::TEXTURE_FILTER_BILINEAR,
    );
    wrap_round(texture.id);
    Some(texture)
}

/// Repeats a latitude-longitude texture east to west and clamps it at the poles.
fn wrap_round(id: u32) {
    // SAFETY: render thread with an active GL context; `id` is a live 2D texture of this thread.
    unsafe {
        raylib::ffi::rlTextureParameters(
            id,
            raylib::ffi::RL_TEXTURE_WRAP_S as i32,
            raylib::ffi::RL_TEXTURE_WRAP_REPEAT as i32,
        );
        raylib::ffi::rlTextureParameters(
            id,
            raylib::ffi::RL_TEXTURE_WRAP_T as i32,
            raylib::ffi::RL_TEXTURE_WRAP_CLAMP as i32,
        );
    }
}

/// A half-float RGBA render target of `width` × `height` without depth, filtered and wrapped as
/// [`wrap_round`] says.
fn state_target(width: usize, height: usize) -> Option<RenderTexture2D> {
    let format = raylib::consts::PixelFormat::PIXELFORMAT_UNCOMPRESSED_R16G16B16A16 as i32;
    // SAFETY: render thread with an active GL context. The texture and framebuffer made here are
    // handed to the `RenderTexture2D` wrapper, which unloads both on drop; on failure both are
    // unloaded here.
    unsafe {
        let texture =
            raylib::ffi::rlLoadTexture(std::ptr::null(), width as i32, height as i32, format, 1);
        if texture == 0 {
            return None;
        }
        let fbo = raylib::ffi::rlLoadFramebuffer();
        if fbo == 0 {
            raylib::ffi::rlUnloadTexture(texture);
            return None;
        }
        raylib::ffi::rlFramebufferAttach(
            fbo,
            texture,
            raylib::ffi::rlFramebufferAttachType::RL_ATTACHMENT_COLOR_CHANNEL0 as i32,
            raylib::ffi::rlFramebufferAttachTextureType::RL_ATTACHMENT_TEXTURE2D as i32,
            0,
        );
        if !raylib::ffi::rlFramebufferComplete(fbo) {
            raylib::ffi::rlUnloadFramebuffer(fbo);
            raylib::ffi::rlUnloadTexture(texture);
            return None;
        }
        raylib::ffi::rlTextureParameters(
            texture,
            raylib::ffi::RL_TEXTURE_MAG_FILTER as i32,
            raylib::ffi::RL_TEXTURE_FILTER_LINEAR as i32,
        );
        raylib::ffi::rlTextureParameters(
            texture,
            raylib::ffi::RL_TEXTURE_MIN_FILTER as i32,
            raylib::ffi::RL_TEXTURE_FILTER_LINEAR as i32,
        );
        wrap_round(texture);
        let colour = raylib::ffi::Texture {
            id: texture,
            width: width as i32,
            height: height as i32,
            mipmaps: 1,
            format,
        };
        Some(RenderTexture2D::from_raw(raylib::ffi::RenderTexture {
            id: fbo,
            texture: colour,
            depth: raylib::ffi::Texture {
                id: 0,
                width: width as i32,
                height: height as i32,
                mipmaps: 1,
                format: 0,
            },
        }))
    }
}

/// Binds `texture` to the texture unit `slot` for the draws that follow (`None` unbinds).
pub(super) fn bind_slot(slot: i32, texture: Option<u32>) {
    // SAFETY: the render thread has an active GL context; this only changes the texture bound to
    // a unit that raylib's default materials leave unused, and restores the active unit.
    unsafe {
        raylib::ffi::rlActiveTextureSlot(slot);
        match texture {
            Some(id) => raylib::ffi::rlEnableTexture(id),
            None => raylib::ffi::rlDisableTexture(),
        }
        raylib::ffi::rlActiveTextureSlot(0);
    }
}

/// Points a world program's climate samplers at their units.
pub(super) fn set_climate_slots(shader: &mut Shader) {
    for (name, slot) in [
        ("climateState", STATE_SLOT),
        ("climateTone", TONE_SLOT),
        ("climateSnowField", SNOW_FIELD_SLOT),
        ("climateSnowNoise", SNOW_NOISE_SLOT),
        ("climateLeaf", LEAF_SLOT),
    ] {
        let location = shader.get_shader_location(name);
        if location >= 0 {
            shader.set_shader_value(location, slot);
        }
    }
}

impl ClimateGpu {
    /// Loads the climate's programs and meshes; `ext` may replace the programs (`climate`,
    /// `clouds`, `winter_lights`).
    pub(super) fn load(
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        ext: &mut dyn RenderExtension,
    ) -> Self {
        let mut pass = load_shader(rl, thread, ext, "climate", PASS_VS, &pass_fs());
        for (name, slot) in ["fieldsA", "fieldsB", "fieldsC"].iter().zip(FIELD_SLOTS) {
            let location = pass.get_shader_location(name);
            pass.set_shader_value(location, slot);
        }
        let mut shell = load_shader(
            rl,
            thread,
            ext,
            "clouds",
            CLOUDS_VS,
            &materials::expand(CLOUDS_FS),
        );
        materials::set_noise_slot(&mut shell);
        let location = shell.get_shader_location("cloudState");
        shell.set_shader_value(location, STATE_SLOT);
        let mut shell_material = rl.load_material_default(thread);
        shell_material.set_shader(&shell);
        let lights_shader = load_shader(rl, thread, ext, "winter_lights", LIGHTS_VS, LIGHTS_FS);
        let mut lights_material = rl.load_material_default(thread);
        lights_material.set_shader(&lights_shader);
        Self {
            pass,
            shell,
            shell_material,
            sphere: Mesh::gen_mesh_sphere(thread, 1.0, 72, 144),
            lights_shader,
            lights_material,
            quad: Mesh::gen_mesh_plane(thread, 1.0, 1.0, 1, 1),
            bodies: BTreeMap::new(),
            timer: PassTimer::from_environment(),
            lights: Vec::new(),
            light_stats: [0; 4],
            light_instances: Vec::new(),
        }
    }

    /// Takes up `baked` as the climate of `body`, uploading its fixed fields and making its
    /// state targets (the earlier climate of the body is dropped). Returns the GPU bytes held.
    pub(super) fn adopt(&mut self, thread: &RaylibThread, body: u32, baked: &Arc<Baked>) -> usize {
        if self
            .bodies
            .get(&body)
            .is_some_and(|b| Arc::ptr_eq(&b.baked, baked))
        {
            return 0;
        }
        let (w, h) = (baked.width, baked.height);
        let [mut a, mut b, mut c] = baked.static_texels();
        let fields = [&mut a, &mut b, &mut c].map(|texels| field_texture(thread, texels, w, h));
        let [Some(fa), Some(fb), Some(fc)] = fields else {
            eprintln!("rom-render: could not upload the climate of body {body}");
            return 0;
        };
        let (nw, nh) = (w * SNOW_NOISE_TEXELS, h * SNOW_NOISE_TEXELS);
        let (Some(sa), Some(sb), Some(sc), Some(sd), Some(noise)) = (
            state_target(w, h),
            state_target(w, h),
            state_target(w, h),
            state_target(w, h),
            state_target(nw, nh),
        ) else {
            eprintln!("rom-render: could not make the climate targets of body {body}");
            return 0;
        };
        if h > MOST_ROWS {
            eprintln!("rom-render: the climate grid of body {body} has more than {MOST_ROWS} rows");
            return 0;
        }
        let mean_rain = (0..h)
            .map(|j| {
                baked
                    .zonal
                    .mean_rain(90.0 - (j as f32 + 0.5) / h as f32 * 180.0)
            })
            .collect();
        let first = self.bodies.get(&body).and_then(|b| b.first);
        self.bodies.insert(
            body,
            BodyGpu {
                baked: Arc::clone(baked),
                fields: [fa, fb, fc],
                state: [sa, sb, sc, sd],
                noise,
                noise_drawn: false,
                drawn: None,
                first,
                mean_rain,
            },
        );
        w * h * (3 * 16 + 4 * 8) + nw * nh * 8
    }

    /// Whether `body` has a climate on the GPU.
    pub(super) fn has(&self, body: u32) -> bool {
        self.bodies.contains_key(&body)
    }

    /// The GL ids of `body`'s fixed fields, its first two state targets and its leaf state.
    pub(super) fn texture_ids(&self, body: u32) -> Option<([u32; 3], [u32; 2], u32)> {
        let b = self.bodies.get(&body)?;
        Some((
            b.fields.each_ref().map(|t| t.id),
            [b.state[0].texture.id, b.state[1].texture.id],
            b.state[3].texture.id,
        ))
    }

    /// How far `body`'s climate has faded in at `clock` seconds of the render clock.
    pub(super) fn fade(&self, body: u32, clock: f32) -> f32 {
        self.bodies
            .get(&body)
            .and_then(|b| b.first)
            .map_or(0.0, |first| {
                ((clock - first) / FADE_SECONDS).clamp(0.0, 1.0)
            })
    }

    /// Draws the climate state of `body` at the render tick `tick` (a year of `year_ticks`),
    /// the year shown being `year`: nothing when it was drawn less than [`STATE_TICKS`] before
    /// for nearly the same year. `clock` is the render clock, which starts the fade-in. Must be
    /// called outside any texture mode.
    pub(super) fn update_state(
        &mut self,
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        body: u32,
        (tick, year_ticks, year): (f64, f64, f32),
        clock: f32,
    ) -> bool {
        let Some(gpu) = self.bodies.get_mut(&body) else {
            return false;
        };
        if gpu
            .drawn
            .is_some_and(|(t, y)| (tick - t).abs() < STATE_TICKS && (year - y).abs() < STATE_YEAR)
        {
            return true;
        }
        let layers = gpu.baked.noise_layers(tick, year_ticks);
        let at = |shader: &Shader, name: &str| shader.get_shader_location(name);
        let pass = &mut self.pass;
        let (w, h) = (gpu.baked.width, gpu.baked.height);
        let location = at(pass, "gridSize");
        pass.set_shader_value(location, [w as f32, h as f32]);
        let location = at(pass, "year");
        pass.set_shader_value(location, year);
        let location = at(pass, "radius");
        pass.set_shader_value(location, gpu.baked.radius);
        for (name, layer) in ["layer0", "layer1"].iter().zip(layers) {
            let location = at(pass, name);
            pass.set_shader_value(
                location,
                [layer.weight, layer.phase, layer.offset, layer.shift],
            );
        }
        let location = at(pass, "zonal");
        pass.set_shader_value(location, [gpu.baked.zonal.swing, gpu.baked.zonal.lag]);
        let location = at(pass, "meanRainRows");
        pass.set_shader_value_v(location, &gpu.mean_rain);
        let stage = at(pass, "stage");
        for (slot, field) in FIELD_SLOTS.iter().zip(&gpu.fields) {
            bind_slot(*slot, Some(field.id));
        }
        if let Some(timer) = &mut self.timer
            && timer.start()
        {
            let [buildings, in_city, wearing, lit] = self.light_stats;
            eprintln!(
                "winter-lights buildings={buildings} in_city={in_city} wearing={wearing} in_winter={lit} points={}",
                self.lights.len()
            );
        }
        let grid = at(pass, "gridSize");
        let (nw, nh) = (w * SNOW_NOISE_TEXELS, h * SNOW_NOISE_TEXELS);
        let noise = (!gpu.noise_drawn).then_some(&mut gpu.noise);
        let targets = gpu
            .state
            .iter_mut()
            .zip(STATE_STAGES)
            .map(|(t, k)| (t, k, w, h))
            .chain(noise.map(|t| (t, NOISE_STAGE, nw, nh)));
        for (target, k, w, h) in targets {
            pass.set_shader_value(stage, k);
            pass.set_shader_value(grid, [w as f32, h as f32]);
            let mut drawing = rl.begin_texture_mode(thread, target);
            // SAFETY: render thread with an active GL context; blending is restored below,
            // after the batch drew with it off (ending the shader mode flushes the batch).
            unsafe {
                raylib::ffi::rlDrawRenderBatchActive();
                raylib::ffi::rlDisableColorBlend();
            }
            {
                let mut shaded = drawing.begin_shader_mode(pass);
                shaded.draw_rectangle(0, 0, w as i32, h as i32, Color::WHITE);
            }
            // SAFETY: as above.
            unsafe {
                raylib::ffi::rlEnableColorBlend();
            }
        }
        if let Some(timer) = &mut self.timer {
            timer.stop();
        }
        for slot in FIELD_SLOTS {
            bind_slot(slot, None);
        }
        gpu.drawn = Some((tick, year));
        gpu.noise_drawn = true;
        gpu.first.get_or_insert(clock);
        true
    }

    /// Binds the loaded planet `body`'s state targets to [`STATE_SLOT`], [`TONE_SLOT`],
    /// [`SNOW_FIELD_SLOT`] and [`LEAF_SLOT`] and its border noise to [`SNOW_NOISE_SLOT`] (`None`
    /// unbinds them).
    pub(super) fn bind_state(&self, body: Option<u32>) {
        let gpu = body.and_then(|b| self.bodies.get(&b));
        let ids = gpu.map(|b| b.state.each_ref().map(|t| t.texture.id));
        bind_slot(STATE_SLOT, ids.map(|i| i[0]));
        bind_slot(TONE_SLOT, ids.map(|i| i[1]));
        bind_slot(SNOW_FIELD_SLOT, ids.map(|i| i[2]));
        bind_slot(LEAF_SLOT, ids.map(|i| i[3]));
        bind_slot(SNOW_NOISE_SLOT, gpu.map(|b| b.noise.texture.id));
    }

    /// Draws `body`'s cloud layer as a shell of radius `radius` round `centre` with the body's
    /// axes `rotation`, lit from `toward_light`, at `opacity`, the eye at `eye`. Binds the body's
    /// state to [`STATE_SLOT`] (the loaded planet's is bound there anyway).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_shell(
        &mut self,
        world: &mut impl RaylibDraw3D,
        body: u32,
        centre: [f32; 3],
        radius: f32,
        rotation: [[f32; 3]; 3],
        toward_light: [f32; 3],
        opacity: f32,
        detail: f32,
    ) {
        let Some(gpu) = self.bodies.get(&body) else {
            return;
        };
        if gpu.drawn.is_none() || opacity <= 0.002 {
            return;
        }
        let fade = opacity;
        let at = |shader: &Shader, name: &str| shader.get_shader_location(name);
        let shell = &mut self.shell;
        let location = at(shell, "centre");
        shell.set_shader_value(location, centre);
        let location = at(shell, "toLight");
        shell.set_shader_value(location, toward_light);
        let location = at(shell, "opacity");
        shell.set_shader_value(location, fade);
        let location = at(shell, "detail");
        shell.set_shader_value(location, detail);
        bind_slot(STATE_SLOT, Some(gpu.state[0].texture.id));
        let [x, y, z] = rotation.map(|axis| axis.map(|c| c * radius));
        let transform = Matrix {
            m0: x[0],
            m1: x[1],
            m2: x[2],
            m3: 0.0,
            m4: y[0],
            m5: y[1],
            m6: y[2],
            m7: 0.0,
            m8: z[0],
            m9: z[1],
            m10: z[2],
            m11: 0.0,
            m12: centre[0],
            m13: centre[1],
            m14: centre[2],
            m15: 1.0,
        };
        // SAFETY: render thread inside a 3D mode; the depth mask and face culling are restored
        // right after the draw.
        unsafe {
            raylib::ffi::rlDrawRenderBatchActive();
            raylib::ffi::rlDisableDepthMask();
            raylib::ffi::rlDisableBackfaceCulling();
        }
        world.draw_mesh(&self.sphere, self.shell_material.clone(), transform);
        // SAFETY: as above.
        unsafe {
            raylib::ffi::rlEnableBackfaceCulling();
            raylib::ffi::rlEnableDepthMask();
        }
    }

    /// Draws this frame's winter lights for an eye at `eye`, the light toward `to_sun`, at
    /// `time` seconds of the render clock: one instanced draw of soft points, added to the
    /// picture.
    pub(super) fn draw_lights(
        &mut self,
        world: &mut impl RaylibDraw3D,
        eye: [f32; 3],
        to_sun: [f32; 3],
        time: f32,
        pixel_angle: f32,
    ) {
        if self.lights.is_empty() {
            return;
        }
        self.light_instances.clear();
        self.light_instances
            .extend(self.lights.iter().take(MOST_LIGHTS).map(|light| Matrix {
                m0: light.phase,
                m1: light.strength,
                m2: 0.0,
                m3: light.colour[0],
                m4: 0.0,
                m5: 0.0,
                m6: 0.0,
                m7: light.colour[1],
                m8: 0.0,
                m9: 0.0,
                m10: 0.0,
                m11: light.colour[2],
                m12: light.position[0],
                m13: light.position[1],
                m14: light.position[2],
                m15: 1.0,
            }));
        let at = |shader: &Shader, name: &str| shader.get_shader_location(name);
        let shader = &mut self.lights_shader;
        for (name, value) in [("viewPosition", eye), ("toSun", to_sun)] {
            let location = at(shader, name);
            shader.set_shader_value(location, value);
        }
        for (name, value) in [("time", time), ("pixelAngle", pixel_angle)] {
            let location = at(shader, name);
            shader.set_shader_value(location, value);
        }
        // SAFETY: render thread inside a 3D mode; the blend mode, depth mask and face culling
        // are restored right after the draw.
        unsafe {
            raylib::ffi::rlDrawRenderBatchActive();
            raylib::ffi::rlDisableDepthMask();
            raylib::ffi::rlDisableBackfaceCulling();
            raylib::ffi::rlSetBlendMode(raylib::ffi::BlendMode::BLEND_ADDITIVE as i32);
        }
        world.draw_instances(
            &self.quad,
            self.lights_material.clone(),
            &self.light_instances,
        );
        // SAFETY: as above.
        unsafe {
            raylib::ffi::rlDrawRenderBatchActive();
            raylib::ffi::rlSetBlendMode(raylib::ffi::BlendMode::BLEND_ALPHA as i32);
            raylib::ffi::rlEnableBackfaceCulling();
            raylib::ffi::rlEnableDepthMask();
        }
    }
}

/// What the climate does this frame on the loaded planet, for the world programs' uniforms:
/// whether its state is bound, its fade-in, the planet's radius, its cloud layer's radius and
/// the clouds' shadow.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct ClimateUniforms {
    pub on: bool,
    pub fade: f32,
    pub radius: f32,
    pub cloud: f32,
    pub shadow: f32,
}

impl ClimateUniforms {
    /// The uniforms for a planet of `radius` tiles whose climate is drawn (`on`), faded in to
    /// `fade`, with the clouds as `settings` say.
    pub(super) fn of(on: bool, fade: f32, radius: f32, settings: &ClimateSettings) -> Self {
        Self {
            on,
            fade,
            radius,
            cloud: radius + cloud_height(radius),
            shadow: if settings.clouds { CLOUD_SHADOW } else { 0.0 },
        }
    }

    /// Sets them on `shader`.
    pub(super) fn apply(&self, shader: &mut Shader) {
        let at = |shader: &Shader, name: &str| shader.get_shader_location(name);
        let location = at(shader, "climateOn");
        shader.set_shader_value(location, i32::from(self.on));
        for (name, value) in [
            ("climateFade", self.fade),
            ("climateRadius", self.radius),
            ("climateCloud", self.cloud),
            ("climateShadow", self.shadow),
        ] {
            let location = at(shader, name);
            shader.set_shader_value(location, value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_layer_shows_from_below_and_from_high_up_but_not_over_the_play() {
        let (h, r) = (cloud_height(95.0), 95.0);
        assert!(h >= CLOUD_HEIGHT_MIN);
        assert_eq!(layer_opacity(1.0, h, r), 1.0, "the sky of the street view");
        assert_eq!(layer_opacity(h * 1.01, h, r), 0.0, "passing through it");
        assert_eq!(layer_opacity(2.5 * h, h, r), 0.0, "over the play");
        assert_eq!(layer_opacity(48.0, h, r), 0.0, "at the home view");
        assert!(layer_opacity(130.0, h, r) > 0.25, "a veil from high above");
        assert!(layer_opacity(3.0 * r, h, r) > 0.8, "from orbit");
    }

    #[test]
    fn the_pass_and_the_world_programs_carry_the_models_constants() {
        let fs = pass_fs();
        assert!(!fs.contains("/*CONSTANTS*/"));
        assert!(fs.contains(&format!("const float LAPSE = {:?};", rom_climate::LAPSE)));
        assert!(fs.contains("uniform float meanRainRows[256];"));
        assert_eq!(MOST_ROWS, 256);
        let world = glsl_climate();
        assert!(world.contains("float climateSnow(vec3 world)"));
        assert!(world.contains("float cloudShade(vec3 world)"));
        assert!(world.contains("uniform sampler2D climateSnowField;"));
        assert!(fs.contains("float climateBorder(vec3 dir)"));
        assert!(fs.contains(&format!("const float SNOW_LOBE = {SNOW_LOBE:?};")));
        assert!(world.contains(&format!("const float CLIMATE_SNOW_BLUR = {SNOW_BLUR:.4};")));
    }

    #[test]
    fn snow_takes_the_light_blue_in_shade_and_never_white() {
        let world = glsl_climate();
        assert!(world.contains("vec3 climateSnowLight(vec3 world, vec3 light, float sunCos)"));
        assert!(world.contains(&format!("const float CLIMATE_SNOW_MOST = {SNOW_MOST:.4};")));
        let white = [0.93_f32, 0.95, 0.99];
        assert!(world.contains("const vec3 SNOW_WHITE = vec3(0.93, 0.95, 0.99);"));
        for i in 0..3 {
            // Full light on a flat top, capped as the shader caps it: short of white.
            let lit = (SNOW_SKY[i] + SNOW_SUN[i].max(SNOW_SUN_LOW[i])).min(SNOW_MOST);
            assert!(lit * white[i] < 0.99, "channel {i}: {}", lit * white[i]);
            // In shade snow is lit by the sky alone, brighter than the ground's ambient.
            assert!(SNOW_SKY[i] > crate::sun::DAY_AMBIENT);
        }
        // Blue in shade, warm in the light, warmer from a low light.
        const {
            assert!(SNOW_SKY[2] > SNOW_SKY[1] && SNOW_SKY[1] > SNOW_SKY[0]);
            assert!(SNOW_SUN[0] > SNOW_SUN[1] && SNOW_SUN[1] > SNOW_SUN[2]);
            assert!(SNOW_SUN_LOW[0] - SNOW_SUN_LOW[2] > SNOW_SUN[0] - SNOW_SUN[2]);
        }
        assert!((0.0..1.0).contains(&SNOW_DUSK) && SNOW_WRAP > 0.0 && SNOW_GLINT > 0.0);
    }

    #[test]
    fn the_world_programs_and_the_pass_carry_the_leaves() {
        let world = glsl_climate();
        for function in [
            "vec4 climateLeafState(vec3 world)",
            "float climateBroadleaf(vec3 world)",
            "vec3 climateAutumn(float key)",
            "vec3 climateFoliage(vec3 albedo, vec3 place, float key, float crown)",
            "vec3 climateFoliageTone(vec3 albedo, vec4 leaf, float key, float crown)",
            "vec3 climateLitter(float key, float turn)",
            "uniform sampler2D climateLeaf;",
        ] {
            assert!(world.contains(function), "{function}");
        }
        assert!(world.contains(&format!(
            "smoothstep({:.4}, {:.4}, latitude)",
            trees::CONIFER_LATITUDES[0],
            trees::CONIFER_LATITUDES[1]
        )));
        let fs = pass_fs();
        assert!(fs.contains("vec3 leafState(vec4 a)"));
        assert!(fs.contains(&format!("const float LEAF_TURN_FROM = {LEAF_TURN_FROM:?};")));
        assert_eq!(STATE_STAGES, [0, 1, 2, 4]);
        assert_eq!(NOISE_STAGE, 3);
        // The leaves' unit is free of every other texture the world programs bind.
        for other in [
            STATE_SLOT,
            TONE_SLOT,
            SNOW_FIELD_SLOT,
            SNOW_NOISE_SLOT,
            super::super::shadow::SHADOW_SLOT,
            super::super::materials::NOISE_SLOT,
        ] {
            assert_ne!(LEAF_SLOT, other);
        }
    }

    /// GLSL's `smoothstep`, including its use with the edges the wrong way round avoided.
    fn step(lo: f32, hi: f32, x: f32) -> f32 {
        let t = ((x - lo) / (hi - lo)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }

    /// `leafAutumn` in Rust.
    fn autumn(x: f32) -> [f32; 3] {
        [1.0 - step(0.6, 1.0, x), x, step(0.45, 0.95, x)]
    }

    /// `leafState` of `climate.fs` in Rust: the mean and the yearly harmonic (°C at the ground)
    /// at the share of the year `year`.
    fn leaf_state(mean: f32, re: f32, im: f32, year: f32) -> [f32; 3] {
        use std::f32::consts::{PI, TAU};
        let swing = (re * re + im * im).sqrt();
        let (warm, cold) = (mean + swing, mean - swing);
        let phase = (TAU * year + im.atan2(re)).rem_euclid(TAU);
        let t = mean + swing * phase.cos();
        let from = LEAF_TURN_FROM.min(warm - 1.0);
        let bare = LEAF_TURN_BARE.min(from - 6.0);
        if phase <= PI {
            return autumn(1.0 - step(bare, from, t));
        }
        let c = autumn(1.0 - step(bare, from, cold));
        let s = (phase - PI) / PI;
        let lo = LEAF_BUD_FROM.max(cold);
        let p = step(lo, LEAF_BUD_FULL.max(lo + 2.0), t).max(step(0.75, 1.0, s));
        let cover = c[0] + (1.0 - c[0]) * p;
        let young = p * (1.0 - c[0]) / cover.max(0.25);
        let old = c[1] * (1.0 - p);
        let turn = old + (-LEAF_FRESH * (1.0 - p) - old) * young;
        let litter = c[2] * (1.0 - step(0.0, 0.8, p.max(0.7 * s)));
        [cover, turn, litter]
    }

    #[test]
    fn the_leaves_turn_fall_and_come_back_smoothly_each_year() {
        // A temperate place (8 °C mean, ±12 K, warmest a little after midsummer), a mild one
        // and a tropical one.
        let places = [(8.0, 0.0, 12.0), (14.0, 2.0, 6.0), (26.0, 0.5, 1.0)];
        for (mean, re, im) in places {
            let steps = 2000;
            let states: Vec<[f32; 3]> = (0..=steps)
                .map(|k| leaf_state(mean, re, im, k as f32 / steps as f32))
                .collect();
            for pair in states.windows(2) {
                // Gradual: no jump between two moments a 2000th of a year apart, except the
                // turn of the leaves where few are left.
                for channel in [0, 2] {
                    let jump = (pair[1][channel] - pair[0][channel]).abs();
                    assert!(jump < 0.03, "{mean} {channel}: {pair:?}");
                }
                if pair[0][0] > 0.25 {
                    assert!((pair[1][1] - pair[0][1]).abs() < 0.03, "{mean}: {pair:?}");
                }
            }
            // The year closes on itself.
            let (first, last) = (states[0], states[steps]);
            for channel in 0..3 {
                assert!((first[channel] - last[channel]).abs() < 1e-3, "{mean}");
            }
        }
        // The temperate place: in full leaf at its warmest, bare with leaves on the ground
        // after its coldest, in leaf again with nothing on the ground by summer.
        let at = |year: f32| leaf_state(8.0, 0.0, 12.0, year);
        let warmest = 0.75;
        assert_eq!(at(warmest)[0], 1.0);
        assert!(at(warmest)[1].abs() < 1e-3 && at(warmest)[2] == 0.0);
        let early = at((warmest + 0.25_f32).fract());
        assert!(early[0] > 0.9 && early[1] > 0.15, "turning: {early:?}");
        let coldest = at(warmest + 0.5 - 1.0);
        assert!(coldest[0] < 0.05 && coldest[2] > 0.9, "bare: {coldest:?}");
        let spring = at(warmest - 0.25);
        assert!(spring[0] > 0.3 && spring[1] < 0.0, "fresh: {spring:?}");
        assert!(at(warmest - 0.05)[2] < 0.05, "the ground clear by summer");
        // The tropics stay green all year.
        for k in 0..100 {
            let state = leaf_state(26.0, 0.5, 1.0, k as f32 / 100.0);
            assert!(state[0] > 0.999 && state[1].abs() < 0.01 && state[2] < 0.01);
        }
        // The two hemispheres are half a year apart: the yearly harmonic changes sign.
        for k in 0..100 {
            let year = k as f32 / 100.0;
            let north = leaf_state(8.0, 3.0, 11.0, year);
            let south = leaf_state(8.0, -3.0, -11.0, (year + 0.5).fract());
            for channel in 0..3 {
                assert!((north[channel] - south[channel]).abs() < 1e-3);
            }
        }
    }

    /// `climateHash` in Rust.
    fn hash(v: [u32; 3]) -> [u32; 3] {
        let [mut x, mut y, mut z] =
            v.map(|c| c.wrapping_mul(1_664_525).wrapping_add(1_013_904_223));
        x = x.wrapping_add(y.wrapping_mul(z));
        y = y.wrapping_add(z.wrapping_mul(x));
        z = z.wrapping_add(x.wrapping_mul(y));
        [x, y, z] = [x ^ (x >> 16), y ^ (y >> 16), z ^ (z >> 16)];
        x = x.wrapping_add(y.wrapping_mul(z));
        y = y.wrapping_add(z.wrapping_mul(x));
        z = z.wrapping_add(x.wrapping_mul(y));
        [x, y, z]
    }

    /// `climateNoise(p).x` in Rust.
    fn noise(p: [f32; 3]) -> f32 {
        let i = p.map(f32::floor);
        let f = [p[0] - i[0], p[1] - i[1], p[2] - i[2]];
        let u = f.map(|f| f * f * f * (f * (f * 6.0 - 15.0) + 10.0));
        let c = i.map(|i| (i as i32 + 32768) as u32);
        let mut sum = 0.0;
        for k in 0..8_u32 {
            let o = [k & 1, (k >> 1) & 1, k >> 2];
            let h = hash([c[0] + o[0], c[1] + o[1], c[2] + o[2]])[0];
            let g = [h, h >> 10, h >> 20].map(|b| (b & 1023) as f32 * (2.0 / 1023.0) - 1.0);
            let mut w = 1.0;
            let mut dot = 0.0;
            for a in 0..3 {
                let d = f[a] - o[a] as f32;
                dot += g[a] * d;
                w *= if o[a] == 1 { u[a] } else { 1.0 - u[a] };
            }
            sum += w * dot;
        }
        sum * 2.6
    }

    #[test]
    fn the_border_noise_has_its_spread_and_stays_within_its_reach() {
        let mut state = 0x9E37_79B9_u32;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state as f32 / u32::MAX as f32 * 400.0 - 200.0
        };
        let (mut sum, mut squares, mut most) = (0.0_f64, 0.0_f64, 0.0_f32);
        let samples = 20_000;
        for _ in 0..samples {
            let mut q = [next(), next(), next()];
            let (mut border, mut amplitude) = (0.0, 1.0);
            for _ in 0..4 {
                border += amplitude * noise(q);
                q = [
                    q[0] * SNOW_LACUNARITY + 5.3,
                    q[1] * SNOW_LACUNARITY + 1.7,
                    q[2] * SNOW_LACUNARITY + 9.1,
                ];
                amplitude *= 0.5;
            }
            border *= 0.868;
            sum += f64::from(border);
            squares += f64::from(border * border);
            most = most.max(border.abs());
        }
        let mean = sum / f64::from(samples);
        let spread = (squares / f64::from(samples) - mean * mean).sqrt();
        assert!(mean.abs() < 0.03, "mean {mean}");
        assert!(
            (0.42..0.58).contains(&spread),
            "standard deviation {spread}"
        );
        // The early way out never cuts a lobe: the noise stays within the reach.
        assert!(most < SNOW_NOISE_MOST, "largest {most}");
    }
}
