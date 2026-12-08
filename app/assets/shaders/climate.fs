#version 330
// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
// The climate state of one planet at one moment (task 222): one texel of the static climate
// grid per fragment (gl_FragCoord over gridSize; rows from the north pole, columns from -180
// degrees), evaluated from the baked fields as rom-climate's Baked::climate and Baked::sky do
// on the CPU (app/docs/climate-model.md, sections 3 to 6). Drawn twice a frame for the planet in
// view, `stage` 0, 1, 2 and 4, into four float targets:
//   stage 0 (climateState): cloud margin, precipitation margin (the weather noise above the
//            thresholds of cloud and of rain or snow, in standard deviations: cloud is
//            smoothstep(-CLOUD_SOFT, CLOUD_SOFT, margin)), sea-level temperature (C), and the
//            snow margin at sea level (K: snow lies at height h tiles where
//            margin + LAPSE * h > 0).
//   stage 1 (climateTone):  the vegetation's green before snow (0 bare, dormant or dried, 1 in
//            full leaf), the storm margin, aridity (1 desert, 0 humid), the chance of rain.
//   stage 2 (climateSnowField, task 225): the snow margin at the smoothed ground height (K)
//            averaged over the four neighbouring texels, its slope from the climate (K a tile),
//            its slope from the ground's height (K a tile), and the smoothed ground height
//            (tiles). The margin over the slope is about the tiles from the snow line.
//   stage 3 (climateSnowNoise, task 225): the snow line's border noise at each texel's
//            direction, on a grid SNOW_NOISE_TEXELS times finer; drawn once a planet.
//   stage 4 (climateLeaf, task 228): the leaves of the broadleaf trees: how much of a crown is
//            in leaf (1 full, 0 bare), the leaves' turn (below 0 fresh spring green, 0 summer
//            green, about 0.5 yellow, orange and red, 1 brown), the leaves lying on the ground
//            (0 to 1), and the vegetation's green (stage 1's, so a program reads both in one
//            fetch).
// The static fields (Baked::static_texels): fieldsA = (annual mean, yearly harmonic re and im,
// ground height), fieldsB = (half-yearly harmonic re and im, moisture x lift, wetness),
// fieldsC = (snow lag, snow limit, weather noise, land share).
out vec4 finalColor;
uniform sampler2D fieldsA;
uniform sampler2D fieldsB;
uniform sampler2D fieldsC;
uniform vec2 gridSize;
uniform float year;
// The two layers of the weather noise: weight, phase, offset (radians), shift.
uniform vec4 layer0;
uniform vec4 layer1;
// The rain belt: its swing (degrees) and lag (share of the year).
uniform vec2 zonal;
uniform int stage;
// The planet's sea-level radius, tiles.
uniform float radius;
// The rain belt's mean chance over the year, by row of the grid (Zonal::mean_rain at each
// row's latitude): a function of latitude only, so taken from the CPU.
uniform float meanRainRows[256];
/*CONSTANTS*/
const float PI = 3.14159265358979;
const float TAU = 6.28318530717959;

float gauss(float x) { return exp(-x * x); }

// The chance of rain over the open sea at latitude `lat` and year `tau` (section 4.1).
float bandRain(float lat, float tau) {
    float s = sin(TAU * (tau - zonal.y));
    float itcz = zonal.x * s;
    float belt = gauss((lat - itcz) / ITCZ_WIDTH);
    float dry = max(gauss((lat - DRY_LAT - 0.5 * itcz) / DRY_WIDTH),
                    gauss((lat + DRY_LAT - 0.5 * itcz) / DRY_WIDTH));
    float north = (TRACK_RAIN - TRACK_SUMMER * s) * gauss((lat - (TRACK_LAT + TRACK_SHIFT * s)) / TRACK_WIDTH);
    float south = (TRACK_RAIN + TRACK_SUMMER * s) * gauss((lat + (TRACK_LAT - TRACK_SHIFT * s)) / TRACK_WIDTH);
    return (RAIN_BASE + RAIN_ITCZ * belt + north + south) * (1.0 - DRY_DEPTH * dry);
}

// The normal quantile (Abramowitz and Stegun 26.2.23).
float probit(float p) {
    p = clamp(p, 1e-4, 1.0 - 1e-4);
    float q = p < 0.5 ? p : 1.0 - p;
    float t = sqrt(-2.0 * log(q));
    float x = t - (2.515517 + 0.802853 * t + 0.010328 * t * t)
                / (1.0 + 1.432788 * t + 0.189269 * t * t + 0.001308 * t * t * t);
    return p < 0.5 ? -x : x;
}

// Degrees of longitude the weather moves east in one cycle (section 5.2).
float drift(float lat) {
    float a = abs(lat);
    return -15.0 * (1.0 - smoothstep(24.0, 34.0, a))
         + 35.0 * smoothstep(26.0, 36.0, a) * (1.0 - smoothstep(58.0, 68.0, a))
         - 10.0 * smoothstep(62.0, 72.0, a);
}

// The pattern one noise layer shows at (lat, lon): carried by the band's wind, moved to
// another row (rom-climate's NoiseLayer::source).
float layerNoise(vec4 layer, float lat, float lon) {
    float atLon = lon - radians(drift(lat)) * (layer.y - 0.5) - layer.z;
    float mirrored = layer.w < 0.5 ? -lat : lat;
    float atLat = clamp(mirrored + NOISE_ROWS_DEG * (4.0 * layer.w - 1.0 - (layer.w >= 0.5 ? 2.0 : 0.0)), -89.0, 89.0);
    vec2 uv = vec2(atLon / TAU + 0.5, (90.0 - atLat) / 180.0);
    return texture(fieldsC, uv).b;
}

// The snow margin at sea level (snow lies where it plus LAPSE times the height is above 0) and
// the lapse over the smoothed ground height there, at `uv`.
vec2 snowParts(vec2 uv) {
    vec4 a = texture(fieldsA, uv);
    vec4 c = texture(fieldsC, uv);
    float lagged = TAU * (year - c.r);
    return vec2(c.g - (a.r + a.g * cos(lagged) - a.b * sin(lagged)), LAPSE * a.a);
}

// The leaves in autumn at its progress `x` (0 summer, 1 bare): cover, turn, litter.
vec3 leafAutumn(float x) {
    return vec3(1.0 - smoothstep(0.6, 1.0, x), x, smoothstep(0.45, 0.95, x));
}

// The leaves' state (climate-model.md section 6.5) at a texel whose first field is `a`: from
// the yearly cycle of the temperature at the smoothed ground height, by its phase (0 the warmest
// moment, pi the coldest), so the year turns smoothly and the hemispheres are opposite. Cooling,
// the leaves turn from LEAF_TURN_FROM and are gone by LEAF_TURN_BARE (sooner where the summer is
// cooler); warming, new leaves come out between LEAF_BUD_FROM and LEAF_BUD_FULL, fresh green,
// and are in full leaf by the warmest moment whatever the climate. The leaves on the ground lie
// from the fall until late spring.
vec3 leafState(vec4 a) {
    float mean = a.r - LAPSE * a.a;
    float swing = length(a.gb);
    float warm = mean + swing, cold = mean - swing;
    float phase = mod(TAU * year + atan(a.b, a.g), TAU);
    float t = mean + swing * cos(phase);
    float from = min(LEAF_TURN_FROM, warm - 1.0);
    float bare = min(LEAF_TURN_BARE, from - 6.0);
    if (phase <= PI) return leafAutumn(1.0 - smoothstep(bare, from, t));
    vec3 c = leafAutumn(1.0 - smoothstep(bare, from, cold));
    float s = (phase - PI) / PI;
    float lo = max(LEAF_BUD_FROM, cold);
    float p = max(smoothstep(lo, max(LEAF_BUD_FULL, lo + 2.0), t), smoothstep(0.75, 1.0, s));
    float cover = mix(c.r, 1.0, p);
    // The share of the leaves that are new (fresh green); while the crowns are nearly bare the
    // last old leaves and the first new ones blend.
    float young = p * (1.0 - c.r) / max(cover, 0.25);
    float turn = mix(mix(c.g, 0.0, p), -LEAF_FRESH * (1.0 - p), young);
    float litter = c.b * (1.0 - smoothstep(0.0, 0.8, max(p, 0.7 * s)));
    return vec3(cover, turn, litter);
}

void main() {
    vec2 uv = gl_FragCoord.xy / gridSize;
    float lat = 90.0 - uv.y * 180.0;
    float lon = (uv.x - 0.5) * TAU;
    if (stage == 3) {
        float colat = radians(90.0 - lat);
        vec3 dir = vec3(sin(colat) * cos(lon), cos(colat), sin(colat) * sin(lon));
        finalColor = vec4(climateBorder(dir), 0.0, 0.0, 1.0);
        return;
    }
    if (stage == 2) {
        vec2 step = 1.0 / gridSize;
        vec2 e = snowParts(uv + vec2(step.x, 0.0));
        vec2 w = snowParts(uv - vec2(step.x, 0.0));
        vec2 n = snowParts(uv - vec2(0.0, step.y));
        vec2 s = snowParts(uv + vec2(0.0, step.y));
        vec2 sum = e + w + n + s;
        float across = max(2.0 * TAU * radius * cos(radians(lat)) * step.x, SNOW_TAP_LEAST);
        float along = max(2.0 * PI * radius * step.y, SNOW_TAP_LEAST);
        vec2 east = (e - w) / across;
        vec2 north = (n - s) / along;
        finalColor = vec4(0.25 * (sum.x + sum.y), length(vec2(east.x, north.x)),
                          length(vec2(east.y, north.y)), 0.25 * sum.y / LAPSE);
        return;
    }
    vec4 a = texture(fieldsA, uv);
    vec4 b = texture(fieldsB, uv);
    vec4 c = texture(fieldsC, uv);
    float angle = TAU * year;
    float seaLevel = a.r + a.g * cos(angle) - a.b * sin(angle) + b.r * cos(2.0 * angle) - b.g * sin(2.0 * angle);
    float ground = seaLevel - LAPSE * a.a;
    float rain = min(RAIN_MOST, bandRain(lat, year) * b.b);
    float cloudChance = min(CLOUD_MOST, CLOUD_BASE + CLOUD_PER_RAIN * rain);
    float stormChance = max(rain * STORM_SHARE * smoothstep(16.0, 28.0, ground), 1e-4);
    float lagged = TAU * (year - c.r);
    float snowMargin = c.g - (a.r + a.g * cos(lagged) - a.b * sin(lagged));
    float w0 = layer0.x, w1 = layer1.x;
    float z = (w0 * layerNoise(layer0, lat, lon) + w1 * layerNoise(layer1, lat, lon))
            / max(sqrt(w0 * w0 + w1 * w1), 1e-3);
    if (stage == 0) {
        finalColor = vec4(z - probit(1.0 - cloudChance), z - probit(1.0 - rain), seaLevel, snowMargin);
    } else {
        float warmest = a.r + length(a.gb) - LAPSE * a.a;
        float wetMean = max(meanRainRows[int(gl_FragCoord.y)] * b.b, 1e-3);
        float green = smoothstep(0.3, 1.0, b.a) * smoothstep(0.0, 12.0, warmest)
                    * smoothstep(2.0, 10.0, ground)
                    * (0.6 + 0.4 * smoothstep(0.25, 0.8, rain / wetMean));
        float arid = 1.0 - smoothstep(0.5, 1.0, b.a);
        if (stage == 4) finalColor = vec4(leafState(a), green);
        else finalColor = vec4(green, z - probit(1.0 - stormChance), arid, rain);
    }
}
