# The climate model

One periodic, parametrised function per planet gives its temperature, the chance of rain, cloud
and thunderstorms, the weather at any moment, the snow lying and the tone of the vegetation. It
is a **pure function of (planet, tick)**: nothing is stepped through time and nothing is carried
between frames. Everything fixed for a planet is baked once from its geography and the match's
seed; at run time only the terms of the year's phase and one advected noise are evaluated.

It is part of the standard game and presentation only (owner, 2026-12-06, task 222): the
simulation never reads it. The model is the crate `rom-climate` (`lib.rs`: bake and evaluation,
`solve.rs`: the elliptic solver, `noise.rs`: the hashes and the weather pattern, `earth.rs`: the
Earth-like test planet, `tests.rs`: the checks); `rom-render` bakes it, draws it and hands it to
the editions (§9, §10). The section numbers below are the ones the code cites.

## 1. Conventions

- **Place.** A unit direction of the planet's frame as the renderer draws it: +y is north (the
  public `Season`'s convention), latitude φ = asin(y), longitude λ = atan2(z, x). The static grid
  is a latitude-longitude grid, rows from the north pole, columns from −180°.
- **Year.** τ ∈ [0, 1), the share of the year gone: 0 the northern spring equinox, 0.25 its
  summer solstice (the public `Season::year`). The game's year is 12 days of light (72,000 ticks
  with the default day), `τ = frac(tick / year_ticks)`. Physical rates (melt per day, rain per
  day) use a climate year of 365 days: the game's year is a compressed Earth year.
- **Units.** Temperature °C; heights in tiles of the game's relief (5 tiles of relief, the public
  `RELIEF`), one tile of height standing for 800 m; distances on the unit sphere in radians of arc
  (1 rad ≈ 6,371 km on Earth).

## 2. The energy balance

The seasonal energy-balance model of Budyko (1969), Sellers (1969) and North (1975), as reviewed
by North, Cahalan & Coakley (1981, *Rev. Geophys. Space Phys.* 19, 91–121; "NCC81"), with the land
and sea of North, Mengel & Short (1983):

    C(x) ∂T/∂t = Q·a(φ)·s(φ, τ) − (A + B·T) + ∇·(D ∇T) − v(φ)·∂T/∂s

| Symbol | Meaning | Value | Source |
| --- | --- | --- | --- |
| Q | solar constant ÷ 4 | 335 W m⁻² | NCC81 §2 |
| A, B | outgoing long-wave radiation `A + B·T`, T in °C | 203.3 W m⁻², 2.09 W m⁻² K⁻¹ | NCC81 appendix I |
| D | heat diffusion on the unit sphere | 0.649 W m⁻² K⁻¹ (D/B = 0.310) | NCC81 appendix I |
| a(φ) | co-albedo `a0 + a2·P2(sin φ)` | a0 = 0.681, a2 = −0.202 | NCC81 appendix I (Legendre fit, present ice and clouds included) |
| s(φ, τ) | daily mean insolation ÷ Q | computed (below) | standard formula; obliquity 23.44° |
| C_land | heat capacity over land (≈ the atmospheric column) | 0.16·B yr = 0.334 W yr m⁻² K⁻¹ | NCC81 §3 |
| C_sea | over the sea's 75 m mixed layer | 4.7·B yr = 9.82 W yr m⁻² K⁻¹ | NCC81 §3 |
| C_ice | over the polar seas, under their ice | 2·C_land = 0.668 | this model (§3.2) |
| v(φ) | heat carried east by the mean wind | 3.0 W m⁻² K⁻¹ rad⁻¹ × u(φ) | this model (§3.3) |
| Γ | lapse rate | 6.5 K km⁻¹ = 5.2 K per tile | ICAO standard atmosphere |

**Insolation.** `s = (4/π)·(h0·sin φ·sin δ + cos φ·cos δ·sin h0)`, `cos h0 = −tan φ·tan δ`
(clamped: polar day and night), `sin δ = sin ε·sin 2πτ`, ε = 23.44°. A circular orbit. Its annual
mean and first two harmonics are taken per row from 96 samples of the year (`s̄ + Re(ŝ₁e^{iωτ} +
ŝ₂e^{2iωτ})`). Their Legendre coefficients reproduce NCC81's table 1 (s2 = −0.477, s11 = −0.796).

**No feedback.** The co-albedo is fixed in time. Snow does not change the albedo (it would make
the system non-linear, and the frequency-domain solution would no longer hold). The present ice
is in the fixed co-albedo already (NCC81's a2).

## 3. The solution in the frequency domain

The forcing is periodic and the equation linear, so `T(x, τ) = T̄(x) + Re(T̂₁(x)·e^{iωτ} +
T̂₂(x)·e^{2iωτ})`, ω = 2π per year, and each part solves a steady elliptic equation:

    B·T̄ − ∇·(D∇T̄) + v·∂T̄/∂s = Q·a·s̄ − A
    (B + iωC(x))·T̂₁ − ∇·(D∇T̂₁) + v·∂T̂₁/∂s = Q·a·ŝ₁
    (B + 2iωC(x))·T̂₂ − ∇·(D∇T̂₂) + v·∂T̂₂/∂s = Q·a·ŝ₂

The temperature at the ground is then `T − Γ·h`.

### 3.1 Closed form on a uniform planet

On a uniform planet (one C, no relief, no zonal gradient for the wind to carry) the Legendre
polynomials are the operator's eigenfunctions, `∇²P_n = −n(n+1)P_n`, so

    T = Σ f_n·P_n(sin φ) / (B + n(n+1)D + iωC)

The annual mean is `T0 + T2·P2(sin φ) + T4·P4`: with the constants above T0 = 14.97 °C and
T2 = −27.80 °C, against the observed 14.9 and −28.0 (NCC81 table 1). The yearly harmonic is
dominated by P1: `A(C)·sin φ·cos(2πτ − π/2 − λ(C))` with

    A(C) = S1 / √((B + 2D)² + (ωC)²),   λ(C) = atan(ωC / (B + 2D))

(the card wrote B; the diffusion of the P1 mode adds 2D). At 45° N: an all-land planet swings
28.6 K (P1 alone 28.4) and peaks 31.8 days after the solstice (P1 alone 32.2); an all-sea planet
1.88 K (1.83) and 92 days (88). The test `the_solve_is_the_closed_form_on_a_uniform_planet` checks
the solved field against the full closed form (n ≤ 4) at several latitudes, within 0.6 K.

### 3.2 Heat capacity from geography

Each cell of the solve grid has the heat capacity of its land share,
`C = f_land·C_land + (1 − f_land)·C_sea'`, where the polar seas are ice-covered:
`C_sea' = C_sea` equatorward of 62°, `C_ice` poleward of 72° (NCC81 fix the ice edge at 72°),
smooth between. Without it the Arctic Ocean's mixed layer kept Siberia mild in winter and cool in
summer. Coasts come out between land and sea by the diffusion itself: mild, late seasons at sea
and on the coasts; strong, early ones inland.

### 3.3 Zonal advection

The mean westerlies carry the sea's mild air onto the western coasts of the continents and leave
their eastern sides continental. A term `v·∂T/∂s` along the latitude circles,
`v = 3.0 W m⁻² K⁻¹ rad⁻¹ × u(φ)`: the atmospheric column's heat capacity (≈10⁷ J m⁻² K⁻¹)
carried at an effective 2 m s⁻¹ over Earth's radius. `u(φ)` is +1 in the westerlies
(between about 30° and 62°, smooth edges) and −0.4 in the trades and polar easterlies. Upwind
differences keep every row diagonally dominant. It changes nothing on a uniform planet (no
zonal gradient), so the closed form still holds. Tuned, not from a source.

### 3.4 The second harmonic

The insolation of the polar regions is a half-wave (polar night), with a strong second harmonic.
Solved, `|T̂₂|` reaches 3.4 K poleward of about 60° where the temperature crosses freezing during
the year, and stays under 1.5 K equatorward of 45°. It is kept (two more channels, one more cosine
a texel): it shapes the polar winter and the snow season there.

### 3.5 Discretisation and solver

Finite volumes on the latitude-longitude solve grid (the static grid ÷ 4: 128 × 64 for a
512 × 256 static grid): cell areas `Δλ·(sin φ_n − sin φ_s)`, east-west conductance
`D·Δφ/(cos φ·Δλ)`, north-south `D·cos φ_edge·Δλ/Δφ` (zero at the poles). Each latitude circle
is solved exactly, a cyclic tridiagonal system (Thomas algorithm with the Sherman–Morrison
correction, factorised once per row): that takes the strong east-west coupling near the poles.
The rows are swept north to south:

- the annual mean (real) with line over-relaxation 1.75 (falls back to plain Gauss–Seidel if it
  does not converge);
- the harmonics (complex) with plain line Gauss–Seidel: over-relaxation diverged on mixed land and
  sea, while Gauss–Seidel converges for any row-diagonally-dominant matrix, as these are.

The sweeps stop when no cell moves by more than 10⁻⁴ K. Sweeps and residuals are in the
`BakeReport` (see the results below).

## 4. Rain

### 4.1 The bands that follow the sun

The chance of rain over the open sea at latitude φ (degrees) and year τ, with
`s = sin 2π(τ − lag)`, the rain belt at `φ_I = swing·s`, and `G(x) = e^{−x²}`:

    R(φ, τ) = (0.035 + 0.33·G((φ − φ_I)/9) + N + S) · (1 − 0.7·max(G((φ − 27 − φ_I/2)/9), G((φ + 27 − φ_I/2)/9)))
    N = (0.09 − 0.03·s)·G((φ − 48 − 4s)/15),   S = (0.09 + 0.03·s)·G((φ + 48 − 4s)/15)

- **The rain belt (ITCZ)** follows the thermal equator (Lindzen & Hou 1988: the Hadley
  circulation follows the latitude of greatest heating). Its swing is `6° + 10° × (land share
  within 20° of the equator)`, land heating more and pulling it farther; its lag is the tropics'
  own thermal lag, taken from the solved `T̂₁` between 5° and 25° (both hemispheres).
- **Dry belts** at ±27°, the edges of the Hadley cells, moving with half the rain belt's swing.
- **Storm tracks** at ±48°, 4° poleward in their summer, stronger in winter.

### 4.2 Moisture along the winds

Along each row in the direction of the band's wind (westerlies between about 30° and 62°,
easterlies elsewhere; both computed and blended by the westerlies' share), from the sea
(moisture 1) over land:

    q ← land·q·exp(−Δs·(1 − r)/L)·exp(−k·climb) + (1 − land)

- `L = 0.9 rad` (about 5,700 km): the scale of continental moisture transport (van der Ent &
  Savenije 2011 find length scales of moisture recycling of thousands of kilometres).
- `r = 0.6·smoothstep(0.05, 0.25, R̄(φ))`: rain-soaked land gives much of its rain back
  (recycling, high over the tropical forests), lengthening the reach.
- `k = 0.35` per tile of climb: the drying ratio of a ridge, 30 % for each 800 m (Smith & Barstad
  2004's linear model; Kirshbaum & Smith 2008 report 0.3–0.5 for ridges of 1–3 km). What a ridge
  takes out never reaches its lee: the rain shadow.
- Two laps round each row, so every place has met the sea upwind.

To that, any coast nearby: `M = land·max(q, 0.8·exp(−d/0.1)) + (1 − land)`, `d` the distance to
the nearest sea (Dijkstra over the grid's eight neighbours, radians of arc).

### 4.3 Orographic rain

The slope along the wind over two texels, `σ = Δh/(2Δs)` in tiles a tile:
`E = (1 + 1.5·smoothstep(0, 0.3, σ))·(1 − 0.4·smoothstep(0, 0.3, −σ))`: more rain on the slopes
facing the wind, less on the lee slopes (a simplified upslope form of Smith & Barstad 2004).

### 4.4 Chances

    P_rain  = min(0.6, R(φ, τ)·M·E)
    P_cloud = min(0.92, 0.06 + 2.4·P_rain)
    P_storm = 0.12·P_rain·smoothstep(16, 28, T)

Cloud about three times as often as rain; storms where it is wet and hot. Rain about a tenth of the
time in the middle latitudes, cloud about a third, storms rare (results below).

## 5. Weather

### 5.1 The noise

A pattern of value noise (a few octaves, warped, stretched along the latitudes;
`noise::pattern`) at each static texel, from the match's seed and the body's id, **ranked along each
row and mapped to a standard normal** (`z = Φ⁻¹((rank + ½)/n)`): every row is exactly normal, so
a place sampling a row at random offsets sees the climate's chances.

### 5.2 Carried by the winds, periodic in the year

Two layers, half a cycle apart; a cycle is 1/24 of the year (150 game seconds). For layer k at
tick t:

    p = frac(t/T_c + k/2),   w = 1 − |2p − 1|,   id = floor(t/T_c + k/2) mod 24
    λ' = λ − drift(φ)·(p − ½) − 2π·h₁(id, k),     φ' = ±φ + 6°·(…h₂(id, k)…)
    z = Σ w_k·z_k(λ', φ') / √(Σ w_k²)

- `drift(φ)` (degrees of longitude a cycle): −15 in the trades, +35 in the westerlies, −10 in the
  polar easterlies, smooth between: the weather moves with each band's wind, differentially, not
  as a solid turn.
- Each layer is carried for one cycle, then starts again elsewhere (a hashed offset, another row
  within 6°, mirrored to the other hemisphere half the time), faded in and out by `w` (the
  flow-map technique of texture advection). A layer's weight is 0 when it jumps, so the weather is
  continuous in time; the two weights always sum to 1 and the variance-keeping sum keeps `z`
  standard normal.
- The cycle id is taken modulo 24 cycles a year, so the weather repeats every year exactly: the
  whole function is periodic.

### 5.3 From noise to weather

With `Φ⁻¹` by Abramowitz & Stegun 26.2.23 (error below 4.5·10⁻⁴):

    cloud  = smoothstep(z_c − 0.25, z_c + 0.25, z),   z_c = Φ⁻¹(1 − P_cloud)
    precip = smoothstep(z_r − 0.20, z_r + 0.20, z),   z_r = Φ⁻¹(1 − P_rain)
    storm  = smoothstep(z_s − 0.15, z_s + 0.15, z),   z_s = Φ⁻¹(1 − P_storm)
    snow share = 1 − smoothstep(−0.5, 2.5, T)        (half at 1 °C: Jennings et al. 2018)

So cloud is where the noise passes the climate's threshold, rain or snow deeper in, storms deeper
still; the share of the time each is above ½ is its chance.

## 6. Ground cover

### 6.1 The snow season (integrated once per texel)

At each static texel, at its own height, from its warmest moment with no snow, two years in steps
of 1/64 year (the second recorded):

    SWE ← clamp(SWE + max(P_rain·20, 0.3) mm/day·snow share(T)·Δt − 4 mm/(day·K)·max(T, 0)·Δt,
                0, 5000 mm)

20 mm a day while it rains or snows (a chance of 0.1 is 730 mm a year), and never less than 0.3
mm a day: the polar deserts still get 50–250 mm a year as fine snow, so land that freezes for a
couple of weeks whitens however far it lies from the sea. Without the floor the driest, coldest
land (the inside of a polar continent, where the moisture of §4 has run out) never gathered 5 mm
and stayed bare poleward of a snowy coastal band (test `snow_never_thins_towards_a_colder_pole`).
The degree-day factor is 4 mm d⁻¹ K⁻¹ (Hock 2003: 3–6 for snow). Snow lies where SWE ≥ 5 mm. The longest run of lying snow
gives the day it settles and the day it is gone; or none, or all year.

### 6.2 Per pixel

The season is stored as a lag and a limit on the yearly harmonic, lagged: snow lies where

    T̄ + Re(T̂₁·e^{iω(τ − lag)}) − Γ·h < limit

(the interval below a limit is symmetric about the coldest moment; the lag moves its centre to
the integrated season's, the limit sets its length: `limit = T̄_texel − |T̂₁|·cos(π·length)`).
None and all year are limits 5 K beyond the texel's range. The height is the bake's ground
height (the grid's, bilinear: the tiles' heights averaged over about a texel and a half), not
the pixel's own: the pixel's follows the tiles' stepped heights and the triangles between them,
so a line taken from it ran along the tile grid (task 225). Only what a point stands more than
0.35 tiles above the smoothed ground counts as its own height, at the lapse rate: a mountain's
peaks whiten before its slopes and the plain, while the steps of plains and hills stay under
that and never show. Trees, crops and buildings take the snow of the ground under them (their
instance's origin), so a tree and the ground at its foot agree; rock features take their own
point's, so the peaks of a mountain object whiten first.

### 6.3 Vegetation

The Köppen–Geiger dryness limit for B climates (Kottek et al. 2006): annual precipitation
`P_ann = mean P_rain · 20 mm · 365` against `20·T̄ + 140` mm; `W = P_ann / limit`.

    arid  = 1 − smoothstep(0.5, 1, W)                         (desert 1, steppe between, humid 0)
    green = smoothstep(0.3, 1, W) · smoothstep(0, 12, T_warmest) · smoothstep(2, 10, T)
            · (0.6 + 0.4·smoothstep(0.25, 0.8, P_rain/P̄_rain)) · (1 − snow)

Bare deserts, short-seasoned tundra (warmest month under about 10 °C), dormant in the cold,
browning in a dry season.

### 6.4 The snow line's border (task 225)

The line between snow and bare ground is a soft, flowing border, fixed on the planet. With
`m = limit − T_lag + Γ·h_ground` the margin above (kelvin) and `p` the peak's own height term:

1. **Blur of the grid.** The climate pass (stage 2, the snow field, on the climate grid) reads
   `m` at the four neighbouring texels of each texel; their mean is `m̄`, their differences the
   slopes `|∇m_climate|` and `|∇(Γ·h_ground)|` (kelvin a tile), and it stores those with the
   mean smoothed height. The mean hides the texels of the climate grid, where the first snow of
   a season meets land that never has any (the limit jumps by 5 K or more from one texel to the
   next). A pixel reads the field bilinearly: one fetch.
2. **Distance from the line.** `d = (m̄ + p) / g` with `g = max(|∇m_climate|, 0.5 K/tile) +
   |∇(Γ·h_ground)|`: roughly the tiles from the line. Where the climate's jump sets the line it
   is measured in tiles however steep the jump; where the climate barely changes, in kelvin
   (0.5 K a tile), so the line wanders further.
3. **Lava-lamp lobes.** `n` is four octaves of gradient (Perlin-style) noise on the sea-level
   sphere (3D position, so no seam at the poles or the date line), lattice 36 tiles for the
   largest lobes, each octave 2.17 times finer and half as strong (down to about 3.5 tiles), its
   standard deviation a half; its input is warped by two more octaves (`x + 0.9·w`, in lattice
   spacings: domain warping, the rounded, folded lobes and islands of a lava lamp). It is drawn
   once a planet (stage 3) into a texture twice as fine as the climate grid, so a pixel reads it
   with one fetch (computing it per pixel halved the frame rate). The line moves
   by `8·n` tiles where the climate sets it, less where the height does
   (`8 · max(|∇m_climate|, 0.5) / g`), so mountain snow stays on the mountains.
4. **Blurred margin.** Snow lying is `smoothstep(−2.5, 2.5, d + sway·n)`: it thins from full to
   none over 5 tiles. The ground's cover is that times its flatness; grass blades give way one by
   one across the same band (each at its own depth of snow, the rest a little shorter), so the
   grass thins into the snow instead of standing in a wall along a sheet's edge.

The noise depends on the position only: the shape never crawls, and the border moves only as the
season moves the margin, the lobes advancing and retreating through the same fixed landscape.
Further than `2.5 + 8 · 2.4` tiles from the line (the noise stays under 2.4) the noise is not
read. One function, `climateSnow`, serves the ground, grass, features, buildings and units.

### 6.5 Autumn: the leaves turn, fall and lie (task 228)

The leaves follow the yearly cycle of the temperature at the smoothed ground height,
`T = T̄ − Γ·h + |T̂₁|·cos ψ`, by its phase `ψ = 2πτ + arg T̂₁` (0 at the place's warmest moment, π
at its coldest): a function of the place and the year only, so it is gradual, repeats every year,
and the two hemispheres are half a year apart (`T̂₁` changes sign). The climate pass (stage 4)
writes per texel the leaves' state: `cover` (how much of a broadleaf crown is in leaf), `turn`
(below 0 the fresh green of spring, 0 summer green, about 0.5 yellow, orange and red, 1 brown),
`litter` (the leaves lying on the ground), and in its fourth channel the vegetation's `green`
(stage 1's, §6.3), so that a program reads the season in one texture fetch.

- **Cooling** (ψ from 0 to π): the autumn's progress `x = 1 − smoothstep(T_bare, T_from, T)`
  with `T_from = min(14 °C, T_warmest − 1)` and `T_bare = min(2 °C, T_from − 6)` (the leaves of
  woods with cooler summers turn sooner, and every place is in full leaf at its warmest).
  `turn = x`, `cover = 1 − smoothstep(0.6, 1, x)`, `litter = smoothstep(0.45, 0.95, x)`.
  Temperate broadleaf woods colour as the daily mean falls
  through about 10 °C and are bare near freezing, as Earth's do; where the winter stays mild the
  leaves turn only part of the way and stay on.
- **Warming** (ψ from π to 2π): from the state at the coldest moment, new leaves come out as the
  temperature rises from 5 °C (or the coldest, if warmer) to 11 °C (at least 2 K more), and the
  last quarter of the half-year brings them to full leaf whatever the climate:
  `p = max(smoothstep(lo, hi, T), smoothstep(0.75, 1, s))`, `s` the share of this half gone.
  `cover` grows from its winter value to 1; the new leaves start a fresh, light green (turn −0.6)
  and darken to summer green as `p` reaches 1, the last old leaves greening with them. The litter
  fades over the winter and spring (`× 1 − smoothstep(0, 0.8, max(p, 0.7·s))`) and is gone by
  late spring.
- **The tropics** never cool to `T_from`: their woods stay green all year (the dry season still
  browns them through `green`, §6.3).

The world programs read the state with `climateLeafState(point)` (unit 4) and colour with one
function, `climateFoliage(albedo, point, key, crown)`, shared by trees, grass and the ground
(`climateFoliageTone(albedo, leaf, key, crown)` is the same from a state already read). Trees read
the state once per tree, in the vertex stage, at the tree's point on the ground; the ground reads
it per pixel (in place of the green it read before; see §11 for why not per vertex); grass
blades per blade:

- **Broadleaf crowns** (`crown` 1, read at the tree's point on the ground): summer green →
  yellow-green → an autumn colour picked by the tree's `key` (golden yellow, orange, red or
  russet, each shading into the next) → brown; each tree also turns a little earlier or later
  (±0.17 of the turn). The key comes from the tree itself: two bits of the leaves' vertex alpha
  drawn from the tree's seed (four per tile), shifted by a hash of the tile and a slow noise
  across the land, so a wood is mottled in stands, not tinted. Where `cover` falls the crown turns
  to bare twigs (a warm umber a little lighter than the leaves, only slightly darker between the
  twigs, so a bare crown reads as wood and not as charred), the last leaves in clusters.
  The crowns are solid meshes, so a bare tree is drawn as a twiggy crown, not see-through, and
  still casts its full shadow.
- **Conifers** (spruces, pines, and the undergrowth of a mostly coniferous wood) carry an
  evergreen bit in the same alpha and keep their colour all year; snow lies on them as before.
- **Grass blades and ground plants** (`crown` 0): straw in autumn, tan when dormant, fresh green
  in spring; the dry season and the cold brown them as `green` says (§6.3), as before. A slow
  noise of the place (about a tile across; the ground and the blades read the same one) mottles
  them in patches, so open ground is not one even olive-brown: some patches turn sooner or stay
  greener, some dry a little more, and in autumn some take a russet-red tint (the reddish
  accents the owner asked to keep).
- **Fallen leaves** lie on the floor of a broadleaf wood (the ground's forest-floor share times
  the share of broadleaf trees there, the forests' own `conifer_share` mirrored in GLSL) and a
  little beyond its edge, broken by noise, in warm patches of the same colours (one noise lays out
  the patches and picks their colour, the same that varies the wood floor's tone; a finer one
  draws single leaves), browning as the crowns go bare (`climateLitter(key, turn)`: brown from
  turn 1 and all winter and spring). Snow lies over them (it is
  laid after). They never show on the sea, rivers or lakes (drawn by the sea program), nor on
  ground that is not a wood's floor: plains, roads and city ground (buildings and roads are
  models) stay as they are.

### 6.6 The snow material (task 229)

Wherever snow lies (the ground, roofs and ledges, the dusting on units, the tops of crowns, crops
and rocks) it is drawn with one material, not a flat white: two shared GLSL functions, the same in
every program.

- **`snowLying(p, cover, depth, grain, lumps, px)`** (`assets/shaders/materials.glsl`) gives the
  snow's tone and its relief, from `cover` (the share of the surface it covers: the climate's
  snow, the face's slope and the patches). The relief is broad drifts (a value noise of about
  three times `grain`) and, as `lumps` says, soft lumps (one of `grain`; 0 saves their texture
  fetch), each fading out where it would be finer than a pixel, times a rounded shoulder of the
  cover, `c·(2 − c) + 0.6·c·(1 − c)`: where a patch ends the snow
  rounds off over its edge, a little raised just inside it. `depth` is the relief on a flat top,
  less on slopes. The tone is 0.93 in the hollows (a little bluer) to 1 on the lumps. The programs
  tilt the normal by the relief (the derivative bump of the other materials) and light it:
  - the ground: drifts about a tile across and no lumps (their fetch cost 2 % of the frame in a
    snowy street view), relief up to 0.18 tiles on flat ground (none on slopes steeper than about
    66°), close up only: it fades out as a pixel grows from 0.02 to 0.05 tiles (the home view
    keeps the smooth snow it had; there the drifts read as a mottled texture), and its texture
    fetch is skipped beyond. Where the snow thins (the band of §6.4), it lies in patches with
    rounded edges instead of a uniform veil: `smoothstep(n − 0.12, n + 0.12, snow)` with `n` a
    noise of about 0.75 tiles between 0.1 and 0.9 (faded to the plain cover from afar), so the
    patches cover the share the climate says;
  - roofs and ledges: the patches of §9, their colour edge as before (`smoothstep(0.62, 0.68)`,
    so they keep their share of a roof), their relief rising over a wider band inside it
    (`smoothstep(0.62, 0.75)`), lumps of 0.08 tiles, relief 0.05 tiles on flat tops and 0.02 on a
    roof's slope; a unit's dusting barely raised (0.008);
  - crowns, crops and rocks: lumps of 0.1 tiles, relief up to 0.03 tiles.
- **`snowGlint(p, eye, sun, n, px)`** (`materials.glsl`): rare grains of ice (3.5 % of cells of
  1/48 of a tile) that catch the light, each from its own narrow range of directions halfway
  between the eye and the light (the half vector), so they twinkle as the view or the light moves
  and hold still while neither does; only on faces towards the light and only close up, where a
  grain is a few pixels wide (none from the home view). The programs add
  `CLIMATE_SNOW_GLINT` (0.4) times it to the snow's colour. The land program passes the eye's
  direction from the planet's centre rather than from the pixel (see §11).
- **`climateSnowLight(world, light, sunCos)`** (the climate block, `scene/climate.rs`): how snow
  takes the light, from the program's own light for the snow's normal (`terrainLight`) and that
  normal's cosine with the light. It takes the direct light (after shadows and the clouds' shade)
  back out of `light`, `direct = ((light.g − N.g·(1 − day))/day − A)/D`, and the shadow's share
  from `direct / sunCos`. Snow then takes it as a soft, slightly translucent surface: the light
  wraps 0.4 past the terminator, `soft = clamp((sunCos + 0.4)/1.4) · reach`; the sky alone leaves
  it a cool blue-white (`SNOW_SKY` = 0.57, 0.66, 0.83, dimmed to 65 % as the light reaches the
  horizon); the light adds a warm white (`SNOW_SUN` = 0.52, 0.45, 0.28), warmer when low
  (`SNOW_SUN_LOW` = 0.62, 0.42, 0.28, from 0.4 down to 0.05 of the light's height); the sum is
  capped at 0.99. At night it is the ground's night light, as before. The programs mix it with
  their light by the snow's cover. Times `SNOW_WHITE` (0.93, 0.95, 0.99) and the tone, lit snow
  stays short of white (at most about 234, 240, 250 in 8-bit colour, before a glint) and shade on
  snow is blue, not grey.

The rules of task 222 stand: never on the owner's colour, about a seventh of a roof (under a
third on all but the rarest roof), and where snow lies never depends on the light (task 224).

## 7. Determinism

The bake runs on the CPU in `f64` in one fixed order (rows north to south, ranks sorted with the
index as a tie-break, Dijkstra's heap keyed by bits and index), from the geography, the match's
seed and the body's id only. The stored fields are rounded to 1/1024 so that machines whose maths
libraries differ in the last bit of a sine still store the same values (a value falling exactly on
a rounding edge could still differ; presentation only either way). `Baked::checksum` compares
two machines' bakes. The GPU's per-frame state may differ in the last bits between graphics cards:
compare it within a tolerance.

## 8. What was simplified

- One axis tilt (Earth's) and a circular orbit for every planet; the public 12-day year.
- No snow–albedo, cloud or water-vapour feedback; a fixed co-albedo by latitude.
- No ocean currents: western Europe on the test planet is several kelvin colder in winter than
  Earth's (the Gulf Stream), and coasts with cold currents are not cooler.
- Winds are zonal only: no monsoon circulation, no southerly moisture (the Gulf of Mexico's into
  North America's plains), no meridional storm paths.
- The lapse rate from sea level everywhere (high plateaus heat more than this in summer).
- Clouds and rain are chances times a noise, not a dynamic: fronts do not organise; the weather
  of a place repeats every year.
- Snow only melts by temperature (no sun, no rain on snow); no diurnal cycle in the snow.
- Sea "snow" in the bake stands for sea ice; the sea program does not draw it.

## 9. Bake and drawing in the game (task 222)

- **Bake** (`rom-render/src/climate.rs`, `ClimateStore`) on a thread of its own
  (`rom-climate-bake`), never on the render thread: for the loaded planet from its surface as the
  render thread takes it up (the land and sea and the ground's height sampled 2 × 2 a texel from
  `Globe`), again after each repaint (the same surface and seed give the same bake); for each
  other habitable body the star-system view shows, a uniform planet (half land, flat) until its
  surface is seen. A body keeps its last bake while the next is under way. Grid: 512 × 256 from
  a face of 96 tiles up, 256 × 128 from 48, 128 × 64 below and for uniform planets.
- **Static textures** (`scene/climate.rs`): three RGBA32F images per body, filtered, repeating
  east to west and clamped at the poles: (T̄, Re T̂₁, Im T̂₁, h), (Re T̂₂, Im T̂₂, M·E, W), (snow lag,
  limit, weather noise, land): 48 bytes a texel, 6.3 MB for 512 × 256.
- **Climate state** (`assets/shaders/climate.fs`): one fragment pass a texel, four times, into
  four RGBA16F targets on the same grid (the third the snow field of §6.4, task 225; the fourth,
  stage 4, the leaves of §6.5, task 228), for the loaded planet and for the bodies the star-system view
  showed the frame before, drawn again once half a game second (10 ticks) has passed or the year
  shown moved (the weather moves about a third of a texel a game second, so the steps are not
  seen; a paused game draws none). The yearly mean of the rain belt comes from the CPU per row
  (a function of latitude only). `climateState` = cloud margin, precipitation margin,
  sea-level temperature, snow margin at sea level `limit − T₁,lag`; `climateTone` = green (before
  snow), storm margin, aridity, rain chance; the snow field = margin at the smoothed ground height
  blurred over the neighbouring texels, its slope from the climate and from the ground (K a
  tile), the smoothed ground height (tiles). A fourth stage draws the snow line's border noise
  once a planet, into an RGBA16F target twice as fine each way. Its cost does not depend on the
  window or the zoom.
- **The ground, sea, feature, model, stain and grass programs** read the loaded planet's state
  (texture units 8 and 9, the snow field on 10, the border noise on 11 and the leaves on 4;
  `glsl_climate`): snow
  lies where `margin + Γ·h_ground > 0` (§6.2), its border as §6.4 says, on the flatter ground,
  and never by the light (where it lies does not depend on the light; how it looks does: the snow
  material of §6.6); the vegetation browns toward its dormant tone as `green` falls, and turns, falls and lies in
  autumn as §6.5 says; the clouds shade
  the direct light where the ray toward the light that represents the sun crosses the cloud
  layer (by up to 55 %). On snow the territory's tint is kept faint (the fog of war's darkening
  stays whole). The climate's snow replaces the fixed snow line of the feature objects. Buildings carry
  a few patches on their upward faces (a noise pattern of where they stand, mostly at a sixth of
  a tile so every roof gets its own: about a seventh of a roof on average, under a third on all
  but the rarest roof), units a light dusting; never on the owner's colour.
- **The cloud layer**: a sphere shell (`assets/shaders/clouds.*`) at `max(0.045·R, 6)` tiles above
  sea level (above the 5 tiles of relief), read from the same state, so every zoom shows one picture: full in the sky of the
  street view, gone while the eye passes through it and over the play, a thin veil from high
  above, nearly full from orbit; round each habitable body with air in the star-system view.
  None on bodies without air.
- **Winter lights** (`assets/shaders/lights.*`): in its local winter (`Baked::winter`: the
  colder part of the yearly cycle, beyond 18–30° of latitude) a finished building may wear strings
  of small lights in red, green, gold, blue and white along its eaves (the bounding box of the
  model's body at the height of its lowest side) and its ridge, about 0.3 tiles apart. Which
  buildings is a hash of the match's seed and the building's id: 35 % within 12 tiles of a city,
  14 % elsewhere, 6 % of wall and field pieces; never units, ruins (wrecks are not buildings) or
  buildings under construction or in the air. Each point flickers and chases along its string at
  its own phase, brightest at dusk and at night, faint by day; drawn as soft points (one instanced
  draw, added to the picture, at most 24,000), none beyond 75 tiles from the eye.
- **The CPU** evaluates the same functions (`Baked::sky`, `Baked::climate`, `Baked::winter`) at
  any point: the HUD's season by the clock ("Winter (north)"), the winter lights' strength, and
  an edition's rain and snow particles, sound and lightning. It never reads the textures back.
- **Settings** (`ClimateSettings`, `RenderBridge::publish_climate`): clouds on or off, seasons
  on or off (off holds the year at `fixed_season`, a northern spring), winter lights on or off.
  The player sets them like the other graphics settings: in the launcher's settings and on the
  command line (`--clouds on|off`, `--seasons on|off|spring|summer|autumn|winter`, a named
  season being the north's and kept all match, `--winter-lights on|off`; a loaded game keeps
  them), and during a match in the game menu (Weather: Clouds, Winter lights; Seasons: turning
  or one of the four), applied at once. `ROM_CLOUDS=0`, `ROM_WINTER_LIGHTS=0` and
  `ROM_SEASON=<share of the year>` override them.

## 10. For the editions

`docs/hd-seams.md`: the `climate_baked` hook, `FrameContext::climate` (`ClimateFrame`: the bake,
the moment shown and the GL ids of the fields, the state and the leaves), `cloud_layer` and `winter_lights`
to replace the game's drawing, and the programs `climate`, `clouds` and `winter_lights` through
the `shader` hook. The climate reveals no more of unexplored land than the globe already does.

## 11. Cost in the game

Task 222, on a shared machine (load average about 10), so the figures are rough:

- **Bake** of a planet of face 192 (grid 512 × 256, solved on 128 × 64) on its own thread: 2.2–2.3 s
  in `bake_at_full_size` (release, one core; checksum `cd3a89b50cdd496a` for the Earth-like
  planet, as the model's first version), 2.8–4.0 s in a running game beside the render and
  simulation threads; 8.9 MB of CPU memory; on the GPU 13.6 MB (three RGBA32F field images, three
  RGBA16F state targets, the border noise at 1024 × 512 RGBA16F; task 225 added the last two;
  task 228 adds a fourth state target, 1 MB more). A uniform planet (128 × 64) is a small part of that.
- **The state pass** (`ROM_CLIMATE_TIMING=1` prints its GPU time from GL timer queries): 1.1–1.3 ms
  of GPU time for both stages on 512 × 256, drawn at most twice a game second, so about 0.05 ms a
  frame on average.
- **`--bench 10`** (`--single-planet --sphere 192 --seed 1 --players 2 --ai none --sun fixed`,
  the parent build and this one run alternately, two runs each, average fps):

  | Size | View | Before | After |
  | --- | --- | --- | --- |
  | 1280 × 800 | home | 56.8 | 53.1 |
  | 1280 × 800 | street (`--look-at ter.forest,8`) | 55.5 | 53.9 |
  | 1920 × 1080 | home | 40.1 | 39.5 |
  | 1920 × 1080 | street | 37.7 | 37.8 |

  The cloud layer is not drawn at the zooms of play (from 60 tiles up only); a first version that
  showed a faint veil at the home view cost about 3 ms a frame at 1920 × 1080.
- **The snow line's border** (task 225), `--bench 20` at 1920 × 1080, the same options, the parent
  build (0.190.1) and this one alternately, two runs each, average fps; home view at
  `ROM_SEASON=0.3` (the home city's winter, its snow line in view), street view
  (`--look-at ter.forest,8`), and the edge (`--orbit 100,34,12,0`, `ROM_SEASON=0.13`, the line
  across the open plain):

  | View | Before | After |
  | --- | --- | --- |
  | home | 50.8 | 49.9 |
  | street | 45.1 | 48.0 |
  | edge | 47.7 | 48.8 |

  Within the machine's noise (it was shared with another build). The street view gains a little:
  fewer grass blades stand in the snow band. A first version that evaluated the noise and four
  taps of the climate per pixel and per grass vertex fell to 21 fps at the home view; hence the
  snow field in the climate pass and the noise drawn once.

- **Autumn** (task 228): one more RGBA16F target on the climate grid (the leaves, 1 MB at
  512 × 256), drawn with the others every 10 ticks; the world programs read it once per tree
  (vertex stage), per grass blade and per land pixel, where the land's read replaces the green's
  read it had. On graphics chips that run a program 8 or 16 pixels at once (Intel's) the land
  program sits at the edge of its register budget: a first version that passed the season from
  the vertex stage in one more varying made it fall back to 8 pixels at once, about 12 % slower
  in the street view; reading the season in the fragment stage instead keeps 16. `--bench 20` at
  1920 × 1080 with `ROM_SEASON=0.15` (autumn at the home city), the parent build (0.192.1) and
  this one alternately, two runs each, average fps, on a shared machine (load average about 15):

  | View | Before | After |
  | --- | --- | --- |
  | home | 35.5 | 34.0 |
  | street (`--look-at ter.forest,8`) | 31.6 | 30.7 |

  Within the machine's noise. Without grass (`--grass off`, `--bench 10`, street view), where
  the land program counts most: the first version 43.0 fps against the parent's 48.7; this one
  41.5 against 42.3 in a later, busier session.

- **The snow material** (task 229): on a snow pixel one texture fetch (drifts) on the ground close
  up and none from afar, two on roofs, ledges and crowns (drifts and lumps), the glint's hash and
  the snow light's few dozen operations. The land program stays at 16 pixels at once on Intel's
  chips (checked with `INTEL_DEBUG=fs`): computing the glint from the pixel's own eye direction,
  in either place, kept the vector to the eye (shared with the material's distance at the top of
  the program) live through it and pushed it to 8; the land program takes the eye's direction
  from the planet's centre instead (the glints still move with the view). `--bench 20` at
  1920 × 1080, `ROM_SEASON=0.3` (the home city's winter, every view in snow), the parent build
  (0.194.0) and this one alternately, two runs each, average fps, on a shared machine (load
  average 7 to 10):

  | View | Before | After |
  | --- | --- | --- |
  | home | 48.4 | 46.7 |
  | street (`--look-at ter.plain,6`) | 39.9 | 37.7 |

  About 4 to 5 % where the whole picture is snow; a first version that also drew lumps on the
  ground (a second fetch there) cost about 2 % more in the street view.

## 12. Results on the Earth-like test planet

`earth.rs`: rough continents (a few dozen points each) with the western cordillera of North
America, the Andes, the Himalaya and Tibet, the Alps, the East African highlands, the
Appalachians, the Urals, and the ice sheets of Greenland and Antarctica. 256 × 128, solved on
64 × 32 (test `earths_belts_and_snow_lines_fall_where_earths_do`):

| Lat | T̄ sea level | T Jan, land | T Jul, land | Rain chance, sea | Rain chance, land | Snow lying, low land (share of the year) |
| --- | --- | --- | --- | --- | --- | --- |
| 80 N | −10.9 | −33.4 | −5.9 | 0.036 | 0.025 | 0.75 |
| 70 N | −7.5 | −22.7 | 5.2 | 0.045 | 0.032 | 0.73 |
| 60 N | −2.3 | −16.4 | 8.5 | 0.084 | 0.039 | 0.65 |
| 50 N | 4.3 | −9.1 | 14.2 | 0.117 | 0.046 | 0.46 |
| 40 N | 11.4 | −2.7 | 17.2 | 0.092 | 0.044 | 0.16 |
| 30 N | 18.1 | 4.5 | 19.5 | 0.032 | 0.015 | 0 |
| 20 N | 23.7 | 16.3 | 26.1 | 0.039 | 0.023 | 0 |
| 10 N | 27.4 | 22.1 | 27.6 | 0.157 | 0.090 | 0 |
| 0 | 28.8 | 24.8 | 25.2 | 0.253 | 0.180 | 0 |
| 10 S | 27.4 | 25.3 | 22.3 | 0.157 | 0.112 | 0 |
| 20 S | 23.7 | 23.7 | 19.0 | 0.038 | 0.029 | 0 |
| 30 S | 18.1 | 18.4 | 13.3 | 0.032 | 0.021 | 0 |
| 40 S | 11.4 | 6.2 | 1.8 | 0.094 | 0.062 | 0 |
| 50 S | 4.3 | −7.9 | −10.8 | 0.117 | 0.119 | 0.59 |
| 70 S | −7.5 | −4.7 | −17.0 | 0.055 | 0.018 | 1.00 |
| 80 S | −10.9 | −16.4 | −34.3 | 0.000 | 0.005 | — |

Land temperatures are at the ground's height (at 40–50° S the land is mostly the Andes). Against
Earth:

- **Rain belt** at the equator, swinging 8.1° with a lag of 68 days; **dry belts** at 20–30° in
  both hemispheres (sea 0.03–0.04, a sixth of the equator's); **storm tracks** at 40–60° (sea
  about 0.1, rain a tenth of the time). As Earth's zonal precipitation.
- **Deserts** where Earth has them: the Sahara rains 0.004 against 0.019 on the Florida coast
  and the sea at the same latitude; Patagonia, in the Andes' rain shadow, 0.046 against 0.137 on
  the windward Chilean coast; Tibet and Central Asia dry.
- **Snow lines:** no lying snow on low land equatorward of 35°; about two months at 40° N, five at
  50° N, eight at 60° N, nine at 70–80° N; Earth's lowland snow cover reaches about 40° N in
  winter in North America and Asia, and lasts roughly half the year near 55–60° N. The model is a
  little snowy in western Europe (no Gulf Stream, §8).
- **Seasons:** at 50° N the interior of Asia swings 18.0 K and is warmest 29 days after the
  solstice; the French coast 4.8 K, 75 days; the open Atlantic 2.9 K, 118 days. Continental
  winters (60° N land, January −16 °C) are milder than Siberia's (−30 to −40 °C) and summers
  cooler (8.5 against about 15 °C): the diffusion couples the land to the sea more than Earth's
  atmosphere does.
- **Mountains:** the Rockies at 42° N (2.8 tiles, 2,200 m) hold snow from early autumn to early
  summer while the plain beside them has none; the Alps are white in spring and autumn while the
  Hungarian plain is green.

Weather over a year (`rain_comes_now_and_then_and_storms_rarely`, whole latitude circles, shares
of the time above ½):

| Where | Cloud | Rain or snow | Storm |
| --- | --- | --- | --- |
| 45 N land | 0.17 | 0.046 | 0 |
| 45 N sea | 0.35 | 0.123 | 0 |
| 45 S sea | 0.34 | 0.114 | 0 |
| 3 N sea | 0.67 | 0.258 | 0.029 |
| 0, land | 0.47 | 0.155 | 0.009 |
| 24 N land | 0.10 | 0.011 | 0 |

Each share is within 0.03 of the climate's chance there: the noise's thresholds give the climate.

**Bake cost** (`bake_at_full_size`, release build, one core):

| Grid | Solve grid | Sweeps (mean, T̂₁, T̂₂) | Solves | Moisture | Snow season | Noise | Total | CPU memory |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 512 × 256 | 128 × 64 | 167, 304, 200 | 190 ms | 44 ms | 1,350 ms | 48 ms | 1.65 s | 8.9 MB |
| 256 × 128 (debug build) | 64 × 32 | 45, 89, 59 | 94 ms | 63 ms | 703 ms | 119 ms | 0.99 s | 2.2 MB |

Three runs give the same checksum (`cd3a89b50cdd496a` for the 512 × 256 Earth-like planet, seed 1,
body 3). The snow season's integration dominates; it runs once per planet off the render thread.

## References

- Abramowitz, M. & Stegun, I. A. (1964). *Handbook of Mathematical Functions*, 26.2.23 and 7.1.26.
- Budyko, M. I. (1969). The effect of solar radiation variations on the climate of the Earth.
  *Tellus* 21, 611–619.
- Hock, R. (2003). Temperature index melt modelling in mountain areas. *J. Hydrol.* 282, 104–115.
- Jennings, K. S. et al. (2018). Spatial variation of the rain–snow temperature threshold across
  the Northern Hemisphere. *Nat. Commun.* 9, 1148.
- Kirshbaum, D. J. & Smith, R. B. (2008). Temperature and moist-stability effects on midlatitude
  orographic precipitation. *Q. J. R. Meteorol. Soc.* 134, 1183–1199.
- Kottek, M. et al. (2006). World map of the Köppen–Geiger climate classification updated.
  *Meteorol. Z.* 15, 259–263.
- Lindzen, R. S. & Hou, A. Y. (1988). Hadley circulations for zonally averaged heating centered
  off the equator. *J. Atmos. Sci.* 45, 2416–2427.
- North, G. R. (1975). Theory of energy-balance climate models. *J. Atmos. Sci.* 32, 2033–2043.
- North, G. R., Cahalan, R. F. & Coakley, J. A. (1981). Energy balance climate models. *Rev.
  Geophys. Space Phys.* 19, 91–121 (NASA TM-82047 for appendix I's parameters).
- North, G. R., Mengel, J. G. & Short, D. A. (1983). Simple energy balance model resolving the
  seasons and the continents. *J. Geophys. Res.* 88, 6576–6586.
- Sellers, W. D. (1969). A global climatic model based on the energy balance of the
  earth-atmosphere system. *J. Appl. Meteorol.* 8, 392–400.
- Smith, R. B. & Barstad, I. (2004). A linear theory of orographic precipitation. *J. Atmos. Sci.*
  61, 1377–1391.
- van der Ent, R. J. & Savenije, H. H. G. (2011). Length and time scales of atmospheric moisture
  recycling. *Atmos. Chem. Phys.* 11, 1853–1863.
