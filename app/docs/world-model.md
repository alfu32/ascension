# World model: round planets, star systems, continuous zoom

Decided by the owner on 2026-11-13. Supersedes the "one flat map with planets
set in open space" model (`database.md` section 6, `research/03-timeline.md`
"Reaching space").

## What the player experiences

- Every planet is a **sphere**. A planetary-tier player's camera stays around
  the home planet, limited by `age.view_range`; zero allows the whole globe.
- Interplanetary-tier players can zoom continuously from their planet to the
  home star system. Interstellar-tier players can also reach the levels beyond
  a system (the cluster, quadrant and galaxy views, task 162), visit known
  systems and zoom in on their planets. Each player unlocks these
  tiers separately through `age.map_scale`, using the tier's numeric rank.
- Ground, sea and air play happen on planet surfaces. Space play happens in
  star-system space and on the routes between systems.

## Scale

Reference: 800–4,000 large cities fit around the Earth. In game terms a
planet's circumference is **about 100–200 buildings, median 150**, with
roughly 50 % land.

| Quantity | Median | Range |
| --- | --- | --- |
| Building pitch (footprint + spacing) | 5 tiles | — |
| Circumference | 768 tiles (≈ 154 buildings) | 512–1,024 tiles |
| Cube face size *N* (circumference = 4 *N*) | 192 tiles | 128–256 |
| Tiles per planet (6 *N*²) | 221,184 | 98,304–393,216 |
| Land tiles at 50 % | ≈ 110,000 | — |
| Planet radius | ≈ 122 tiles | 81–163 |

Home planets use the median size for fairness; other habitable planets vary.
A 4-tile building on a 122-tile-radius globe makes the curvature visible from
a modest zoom — that is intended.

## Planet surface: a cube sphere

The simulation keeps working on **integer tiles**. A planet surface is a
*cube surface*: six square grids of *N* × *N* tiles joined along their edges.

- **Simulation:** positions are `(face, x, y)` in milli-tiles. Distance,
  neighbours, movement and range checks use the tile metric; across a face
  edge the neighbouring face is unfolded into the current face's plane. At
  the eight cube corners three faces meet instead of four, a small local
  anomaly that gameplay can ignore. All integer and deterministic, as now.
- **Generation:** each tile's centre is mapped to a point on the unit sphere
  (equal-angle cube mapping, computed with deterministic integer
  arithmetic); terrain comes from 3D noise sampled at that point, so there
  are no seams. Sea level by percentile (default 50 %).
- **Rendering:** the same mapping places the tile grid on a sphere of radius
  *R*; each face is split into chunks; sea is a sphere at sea level. Tiles
  near cube corners appear slightly smaller on screen than tiles at face
  centres (about 1.3 ×); gameplay does not see this.

The planet's axis is the `rom-geo` sphere y axis: north is +y, south is
−y. Latitude is zero at the equator; the prime meridian passes through the
centre of face 0 (+z), with positive longitude toward +x (face 1).
Each polar cap covers the poleward 20 % of **latitude** in its hemisphere,
so its default boundary is |latitude| ≥ 72°, perturbed by seamless,
low-frequency 3D integer noise within ±3°. Ice replaces both land and sea,
is not buildable, and does not block sight. Ground movement classes that
cross plain cross ice at 50 % speed; ships cannot cross it.

`map_style.polar_cap_pct` controls that latitude share (0–50; zero disables
caps); `polar_terrain_id` selects the cap terrain by reference. Caps are
applied after sea level and before biomes and starts. Biome coverage counts
only non-ice land, and biomes, resource nodes and start clearings never
replace ice. Player starts must lie within ±60° of the equator by default,
controlled by `start_latitude_max_mdeg` (0–90,000). Existing start spacing
and local fairness rules still apply. All terrain and deposits are generated
before play.

A flat rectangular map remains available as a topology for tests, small
skirmish maps and the existing scenarios.

### Rivers (task 205)

Shallow rivers run from the highlands down to the sea. Land units ford them
from the first age, slower than on the plain (foot 50 %, wheels 40 %, hover
craft 80 %); a unit standing in one takes a quarter more damage. A river is a
natural defensive line, never a wall. Long rivers widen to two tiles over
their last stretch before the sea, and ships sail that wide water (60 %) but
never the narrow river above it.

- **Generation**, after biomes, starts and their guarantees and before the
  resource nodes: a priority flood from the coast over the ground gives every
  land tile the neighbour it drains to (pits fill to their spill height). A
  river starts at a random upland tile (above the lowest 40 % of the land by
  height) whose way down to the sea is as long as a river may be (8 to 48
  tiles), so every landmass with an upland of its own gets rivers, and
  follows that drainage tree down to the sea; it is kept only if it is long
  enough, keeps clear of every start (16 tiles) and does not run beside
  another river, except where it joins one as a tributary. Eight to
  eleven rivers are sought on a home planet, by its land area (some systems
  join as tributaries); a small world (under
  1 024 land tiles) has none, and neither have moons and asteroids (their
  dormant surfaces are barren rock). A river tile replaces whatever the tile
  was (forest, mountain, deposit ground); nodes are placed after the rivers,
  on clear ground. Beds are lowered a little below the ground and never rise
  toward the sea. Integers only, in tile order, from the generator's own
  random source: the same seed gives the same rivers. Flat test maps get
  them too.
- **Drawing:** river tiles carry a water sheet just above their beds, drawn
  with the sea's shallow-water look; its ripples drift downstream (each
  river tile flows toward the tile it was reached from, searching up the
  rivers from the sea). Units in a river stand knee-deep. The minimap draws
  rivers at least a pixel wide. A river is told from other features by its
  look: a feature terrain whose material is a water program.

## The universe

| Level | Contents | Coordinates |
| --- | --- | --- |
| Star map (cluster, quadrant and galaxy views) | star systems, routes between them | 3D system positions (real stars, integers); star clusters on the galactic disk |
| Star system | a star, habitable planets, resource bodies (moons, asteroids, small planets) | continuous integer plane per system |
| Orbit | ships and stations near a body | body + slot |
| Surface | tiles of one habitable planet | `(face, x, y)` |

- **Habitable planets** have a full surface: cities, borders, ground and naval
  battles.
- **Resource bodies** have no surface play. They stay small objects that a
  player owns while a starship stays beside them (the earlier decision).
- By default each **race's home planet** is in its own star system (in the
  Solar map style, task 89, every race has its own planet of one shared system).
  Players of the same race share that planet. This is the default start
  placement, not a rule: the setup option "Together" puts players of different
  races on one planet ("Start placement" below).
- An entity has exactly one **location**: on a surface, in orbit around a
  body, in a system's space, or in transit between systems. Moving between
  levels is an order (launch from a spaceport, land at a site, leave orbit,
  depart along a route), with a duration. A route is charted by its first voyage and a jump
  along it is charged first (task 70, "Routes, jumps and inhibitors").

### The real sky (task 59)

The universe is a piece of the real sky in three dimensions. Every system is a
real star (`star` table, `app/docs/database.md` "Star catalogue") at its real
direction and distance from the Sun, with its real constellation and name
("Vega", "Sirius", "Epsilon Eridani"). Its planets are named after it in orbit
order, "Vega II"; resource bodies "Vega belt" and "Vega II moon".

- **Frame.** x toward right ascension 0h, y toward 6h, z toward the north
  celestial pole, the Sun at 0, 0, 0 (the equatorial frame; right-handed). The
  renderer's frame has y up: it takes x, z and -y, so seen from the Sun the
  constellations are not mirrored.
- **Radial scale.** The real distances run from 4 to over 2 600 light-years.
  The map radius of a star is `100 x sqrt(distance in light-years)`
  (Proxima Centauri about 205, Sirius 293, Vega 500, Deneb 5 100). The square
  root keeps the order of distances and keeps near neighbours apart; a
  logarithm would crowd the nearest hundred stars into a shell, and a linear
  scale would leave the nearby stars in one point. Directions are exact, so
  every constellation keeps its true shape seen from the Sun. Neighbours in
  the map are only approximately neighbours in space (the compression bends
  distances along the line of sight, never across it).
- **Curated positions** (task 161, owner 2026-11-26). The map positions are
  the curated ones: no two systems lie closer than 60 map units. The
  components of one physical multiple are one system (Alpha Centauri with
  Toliman and Proxima Centauri, five rows in all; 740 systems), and the 25
  stars that were too close to a neighbour moved along their line of sight
  (only their map radius changed, so their direction is exact). The list is
  in `app/docs/database.md` "Star catalogue".
- **A match uses a region.** A seeded centre star and the nearest stars to it
  (3D, in map units) until the match has its systems; the region must lie
  within the style's `star_map_radius` of the centre. Routes join real
  neighbours: a spanning tree of the nearest pairs, two routes for every home
  system, then the shortest extra routes between true neighbours (a route is
  refused when another system lies nearer to both its ends than they are to
  each other, or when it passes within 40 units of a system). Route length is
  the integer 3D distance; travel time follows from it as before.
- **Fair homes.** Home systems are chosen among the region's stars whose local
  density (the distances to their three nearest neighbours) is within 70 to
  135 percent of the median, by the farthest-point rule, over 24 seeded
  placements: the smallest spread of that density, then the widest gap, wins.
  After the routes are drawn the universe must also pass: every system
  reachable, two routes per home, equal habitable counts, resource-body value
  within two routes at least 80 percent of the richest home's, and the two
  shortest routes of the poorest home at least 70 percent of the richest
  home's. Since task 163 homes stand only in star clusters with room, and every home
  cluster holds its share of planets and resource bodies ("Jumps between clusters, and fair home
  clusters" below). Layouts failing this are redrawn (up to 64 centres; 256 layouts in a Quadrant or Galaxy,
task 89).
- **Seeing the sky.** F2 switches the "Sky from the Sun" preset: the eye
  goes to the Sun and looks toward the middle of the systems; arrows or a drag
  turn the look; the constellation stick figures are drawn between the member
  stars that are in the match (F3 hides or shows them anywhere on the star
  map). Each constellation is named once, faintly, over its member systems.
  The star map is an ordinary 3D scene with no plane in it (task 79, "A star
  map you fly through" below): the camera flies through the stars as through
  a point cloud; height and distance read from the stars themselves (nearer
  ones larger, brighter and drawn over farther ones, the farthest a little
  faded, names fading with distance) and from the parallax when turning. The
  equatorial plane's rings and the drop lines of task 59 are gone: they were
  mistaken for routes.

### Map styles (tasks 89, 109)

The owner (2026-11-19, restating task 89's presets): "planet : single planet, players can reach
orbit; solar : single, complete solar system; cluster: a cluster of 10-15 solar systems; sector:
a slice of the galaxy (1/6-1/8 th of the total star systems in the database); quadrant (1/8th to
1/4 of the total stars in the database); galaxy : the entire star database." The style decides
which stars of the catalogue a match takes (`map_style.star_region` and its numbers, `database.md`
"Map styles"); the knobs of each system (habitable planets, resource bodies, routes) stay as they
are. The launchers and `--style` list them in this order (`def.sort`); the keys of Planet and
Cluster stay `map.one_world` and `map.many_worlds`, so saves and scripts keep working.

| Style (key) | The match's systems |
| --- | --- |
| Planet (`map.one_world`) | one planet for everyone, whatever the start placement: a seeded catalogue star whose system holds that planet (median size) and three to five resource bodies (its moons and a belt), no other planet and no routes. From the space age ships and orbital craft reach its orbit (tested, `planet_style_reaches_orbit`) |
| Solar (`map.solar`) | one complete star system for everyone: a catalogue star chosen by the seed, whose system holds every player's home, one to three more planets and six to twelve resource bodies, as generated. With separate worlds each race has its own planet of the system. Travel is within the system only |
| Cluster (`map.many_worlds`) | 10 to 15 systems in all, whatever the number of races (each race its own home system, the rest neutral): a seeded star and its nearest neighbours within `star_map_radius`; the seed picks the total |
| Sector (`map.sector`) | a run of catalogue stars in galactic longitude seen from the Sun: a seeded star and the ones after it around the circle, 1/8 to 1/6 of the catalogue (94 to 124 of 745 stars), the count seeded. On the star map it is a slice of the sky around the Sun, like a slice of a pie |
| Quadrant (`map.quadrant`) | the same with 1/8 to 1/4 of the catalogue (94 to 186 stars). Until task 109 it was one of the four galactic quadrants as astronomers number them (163 to 225 stars, up to 30 %, too many) |
| Galaxy (`map.galaxy`) | every catalogue star: 745 systems. Held back by task 89 for want of memory and offered again since task 99, which made system space cost little until it is used ("Scale" below) |

The shares are of the catalogue's star count when the rules load (`region_min_den` and
`region_max_den`: at least 1/8 rounded up, at most 1/6 or 1/4 rounded down), so another catalogue
keeps the proportions. Like a Cluster's centre star, each layout attempt draws its own wedge
(start and count) from the seed, so the retries for fair homes also try other slices.

In Sector, Quadrant and Galaxy most systems are empty of people: beyond the homes each holds up to two
planets and a few resource bodies. The homes are placed and checked as in a Cluster (density band,
farthest-point placements, two routes each, equal contents, comparable value within two routes);
a star's density is measured over its eight nearest neighbours there (three in a Cluster), so no
home sits on the thin rim of the region, and up to 256 layouts are tried (64 in a Cluster).
Routes are the same connected network. Bodies are generated before play, planet surfaces only
when first visited. The launchers list the styles from the data.

#### Start placement

A setup option for every style (owner, 2026-11-18: "on Solar or any other game players can be put
on the same planet"), the `match_option` `start_placement`:

- **Separate worlds** (`separate`, the default): each race on its own home planet; races meet in
  space; nations of one race share their race's planet. The universes are the ones the styles gave
  before the option existed.
- **Together** (`together`): players of different races may share a planet. The generator puts
  every player on one home planet (one home system in the style's region; in Solar one planet of
  the one system), with the usual start spacing and fairness checks on that planet; when the
  planet has no fair room for them all, the players are dealt over two home planets, then three,
  and so on (eight players of three races fitted on one median planet in every style tried).
- **Planet** (task 109, `map_style.shared_home`) has one planet, so every player starts on it
  under either choice (it is not dealt over more planets: a planet without a start for every
  player is a generation error, as in any style).

`rom-mapgen` reads the option (`StartPlacement`, `generate_universe_placed`); `rom universe` and
`rom duel --universe` take `--start-placement separate|together`. The launchers do not offer it
yet.

#### Scale (measured 2026-11-18, release build, two players, seed 1)

Task 89 measured the styles and held the Galaxy back; task 99 made system space cheap. Each cell
reads before → after task 99; memory is the peak resident size, every run under a 6 GB cap.

| Style | Systems | Building the match world | 20 000-tick duel of computer players | 20 000 ticks with ships in space | Save | Star map, 1280×800 |
| --- | --- | --- | --- | --- | --- | --- |
| Cluster | 5–7 | 0.95 s, 119 MB → 0.73 s, 41 MB | 2.5 s, 86 MB → 2.3 s, 32 MB | 7.3 s, 131 MB → 6.8 s, 50 MB (seed 2) | 1.1 MB → 0.3 MB | 57 → 56 fps |
| Quadrant | 163–225 | 6.6 s, 2.3 GB → 1.4 s, 220 MB | 10.3 s, 2.1 GB → 5.3 s, 211 MB | 16.9 s, 2.3 GB → 10.7 s, 228 MB | 18.5 MB → 0.55 MB | 50 → 47 fps |
| Galaxy | 745 | killed at 8.4 GB → 4.0 s, 784 MB | 395 s, 7.4 GB → 15.9 s, 775 MB | not run → 19.1 s, 790 MB | — → 1.2 MB | not run → 13 fps |

Generation (`rom-mapgen`) is quick at every size (1.7 s for the Galaxy). The world used to grow
by about 12 MB a system: `build_space` gives every star system a flat map of up to 512 × 512
tiles, and every per-tile layer of it was stored whole: the movement grids of each movement
class, building occupancy, the path search workspace, the border grid and each player's viewer
counts and explored bits. Task 99 keeps the maps (bodies, markers and positions are unchanged, so
are the state hashes) but stores those layers as one value plus the 1 024-tile chunks someone
has written (`rom-sim` `Tiles`): a map of one terrain keeps one speed per movement class, and
the search workspace is made at a surface's first search. What remains is the terrain itself,
4 bytes a tile (about 730 MB of the Galaxy's 784 MB), which `Surface::terrain()` hands to the
app as a slice. Nothing is generated during the match: the maps exist from the first tick, only
their storage is light. A save writes an untouched system's terrain as one run and its fog as
empty (save format 12). The durations are with the machine otherwise busy; the before figures
for the Galaxy are task 89's.

The Galaxy star map draws at 13 fps (the system view too), the Quadrant's at 47: the per-frame
cost grows with the universe in the app, not in the simulation's tick (open, see task 99's
report).

Screenshots (scripts `tasks/89-*-script.txt`, seed 1, `--ai none`): `img/starmap-style-cluster.png`,
`img/starmap-style-quadrant.png` (quadrant III, the star map at its widest) and
`img/starmap-style-solar.png` (one system; the celestial home's ring beside it), and
`img/solar-system-homes.png` (the Solar system Zavijava with the home planets of three races);
`img/starmap-style-galaxy.png` (task 99, the Galaxy at the star map's widest zoom, script
`tasks/100-quadrant-script.txt` with `--style map.galaxy`).

Task 109 (release build, two players of two races, `rom universe --simulate 6000 --space` and
`--bench 15` on the star map at 1280 × 800, each run under a 6 GB cap). Systems for seeds 1–20,
the celestial home left out: Planet and Solar 1 each; Cluster 10, 15, 12, 12, 11, 10, 15, 15, 10,
10, 14, 10, 14, 10, 15, 12, 15, 12, 12, 11; Sector 103, 109, 112, 120, 102, 120, 124, 110, 94, 94,
94, 118, 97, 121, 96, 104, 106, 107, 116, 109; Quadrant 165, 182, 106, 151, 132, 151, 182, 147,
94, 94, 171, 142, 142, 133, 127, 129, 156, 120, 168, 97; Galaxy 745 (seeds 1–3 run); every layout
fair. The
largest of each: Sector seed 7 (124 systems) builds its match world in 1.9 s at 160 MB peak, runs
20 000 ticks with ships in space in 9.6 s at 167 MB, and its star map draws at 57.5 fps;
Quadrant seed 2 (182) builds in 1.5 s at 216 MB, 20 000 ticks in 24.3 s at 228 MB (the machine
busy with another build), 57.8 fps (task 99's Quadrant: 220 MB, 47–56 fps). Screenshots (script
`tasks/100-quadrant-script.txt`, `--zoom-all --view starmap --ai none`): `img/109-starmap-cluster.png`
(seed 2, 15 systems), `img/109-starmap-sector.png` (seed 7), `img/109-starmap-quadrant.png`
(seed 2), and `img/109-launcher.png` (the launcher's style help in the new order; the list itself
was not opened, its order is tested).

## Camera and visibility by age

| Tier rank | Camera and reach | First seeded age |
| --- | --- | --- |
| 0, planetary | home planet, positive `view_range` limits ground half-width; zero shows the globe | ancient; fusion has zero range |
| 1, interplanetary | home system seen from fusion (task 138); since task 155 ships move and orbit within it from fusion too: the transport, which founds colonies on its other planets (the space frigate too until task 214, which moved it to the starfaring age, key `expansion`) | fusion |
| 2, interstellar | the cluster view of the home's star cluster and the ends of its routes (task 163), and jumps between the systems of that cluster | expansion (shown as the Starfaring Age since task 155) |
| 3, galactic | the quadrant and galaxy views, and jumps between star clusters (task 163) | abundance (the Age of Abundance) |

Research updates the existing camera's limit immediately without moving it.
Starting zoom-out and mouse-wheel zoom obey the same limits. The code reads
ranks and range, never age or tier names.

### Launch, orbit and ground fire (task 43)

Training a space-only mover on a habitable planet queues a `launch` order
against its producing spaceport. After `space.launch_ticks`, it enters that
planet's orbit. An orbit has a body, current integer surface subpoint and
facing. Since task 68 the orbit is geosynchronous: the ship holds over its
subpoint and moves only when ordered (below). The system-plane position stays
at the body's marker for system interactions; the orbit record determines
its actual location, ground visibility and combat footprint. Moving in
system space or travelling leaves orbit; an orbit order to another habitable
body enters its orbit when the ship arrives. Resource-body orbit orders
continue holding the ship near the resource marker.

The planet view places these ships above their subpoint, with raised hulls,
selection rings and hit boxes: eight tiles at first, since task 72 higher the
bigger the ship (below). The ship's ground sight follows
that subpoint. `et_weapon.orbit_only` weapons can hit their declared surface
layers only while orbiting that same body; their ranges are measured from
the subpoint to the target footprint. The seeded corvette and later combat
ships have a separate ground bombardment weapon. The survey ship does not.
Select an orbital ship and right-click an enemy ground unit or building to
attack; the attack hotkey followed by clicking that entity also works. The
ship moves within its orbit toward the target until it is in range, then fires. A short
beam uses the actual shot's target position. Surface weapons reach an
orbital ship only when they have an `orbit` target layer (task 58, below).

### Ships in orbit (task 68)

- **Geosynchronous.** A ship or craft in a planet's orbit stays above the same
  ground point; turning the planet in the view carries it along.
- **Right-click in orbit moves within orbit**: the ship goes to the orbit point above
  the clicked ground point along the great circle, at its own speed, and never
  descends. Attack-move works the same way.
- **Patrol** (order panel, then a click): in orbit the ship circles the planet on the
  great circle through where it is and the clicked point, fighting like an
  attack-move, until given another order; the path is drawn while it is selected.
- **Land** (order panel, for carriers, freighters and craft in orbit) comes straight
  down onto the point below, or says why it cannot (a building or a mountain under the
  hull, too much water, an enemy city; task 72). Lift off keeps its button.
- **Boarding only on the ground**: troops board and leave a ship only once it has
  landed; craft keep boarding and launching from a carrier in orbit.
- **Space freighter** (spaceport, starfaring): right-click a city on another planet of
  the system to run a route there; it lands beside each city in turn, and each
  arrival pays wealth by the planets' distance in the system plane.
- **Satellite** (spaceport, starfaring): launched into orbit above its spaceport,
  unarmed, sees 96 tiles (an eighth of a median planet's circumference); it moves only
  within its orbit and cannot land.
- **Spaceport in the information age** (task 130): the spaceport opens in the information
  age offering only satellites and space probes (a fast orbital scout, 40 tiles of sight,
  that sweeps the planet on a patrol) and the Orbital Survey (every building on the home
  planet, no units); both ships go up into the home planet's orbit before the space age and
  never leave it. Its other ships still arrive in the starfaring age (since task 155 the
  transport in the fusion age; the space frigate was there too until task 214). See `database.md`, "Capitals revealed by
  research" and "The space ages split by distance".
- **Sight from orbit** grows with altitude and hull size (16 to 28 tiles, the survey
  ship more); see `database.md`, "Sight".

Screenshots (scripts `tasks/68-*-script.txt`): `img/orbit-hold-before-turn.png` and
`img/orbit-hold-after-turn.png` (ships over the city before and after the view turns),
`img/orbit-patrol.png` (a patrol's great circle round the planet),
`img/orbit-landing.png` (a transport coming straight down), `img/orbit-freighter-route.png`
(a freighter between the home planet and the colony), `img/orbit-satellite-sight.png` and
`img/orbit-satellite-before-after.png` (the fog before and after a satellite goes up).

### Routes, jumps and inhibitors (task 70)

Ships fly freely inside a star system. Between systems they follow the routes, and three things
shape that (values and tables in `database.md`, "Routes and jumps"):

- **Charting.** A player knows a route once its ship has flown it. The first voyage along a route
  takes five times as long, charting it; the next is quick. Unknown routes are not drawn on the
  player's star map: a faint stub leaves each system it has seen. In the expansion age the
  spaceport's **Enhanced Sensors** reveal every route leaving a system where the player has a ship
  or a planet and remove the delay; in the galactic age **Automated Route Survey** reveals them all.
- **Charging a jump.** A ship sent along a route charges where it is (6 s for a corvette to 12 s
  for a battleship); it cannot move or fire meanwhile and can be hit, and a new order cancels the
  charge. Ships sent together leave together, when the slowest has charged. A charging ship wears
  a ring that fills, in the system and on the star map; its card says "Charging jump to Sirius:
  4 s".
- **Jump from anywhere (task 111).** The owner (2026-11-19): a ship jumps "from anywhere inside
  the system to the edge of an unknown system, anywhere inside a known system; wind-up time still
  applies on departure; the departure takes place from orbit". So a ship charges where it stands
  in its system's space, from the orbit it holds or from open space; a ship landed on a planet
  first lifts off to orbit, then charges. Routes stay: each jump follows a route to a connected
  system. On the last jump of a voyage the ship comes out at the point it was sent to if its
  player has explored that system (the systems the star map does not call "(unexplored)": its
  home system, any system where it or an ally has had a ship, the celestial home, all of them once
  ascended), and at the edge facing where it came from if not; passing through a system it comes
  out at the edge and charges there for the next jump. A right click on a point of another
  system, or on one of its bodies, sends the selected ships there; on the star map the hover over
  an unexplored system says they will arrive at its edge. Screenshots (scripts
  `tasks/111-*-script.txt`, universe seed 1, `--ai none`): `img/111-charging-in-place.png` (a
  fleet charging in open space near its star, far from the rim) and `img/111-arrival-inside.png`
  (four ships jumped home, out beside the home planet rather than at the rim).
- **Jump inhibitors.** A building of the age of expansion (since task 118; it came with the
  first starships before: owner, issue #3, "it doesn't make sense to have them before you can even
  travel in hyperspace"), on a planet. Since task 257 (owner, 2026-12-22, issue #254) it holds a
  **field** around its planet, a circle of the system's plane (stat `field_radius`, base
  `et_inhibitor.field_radius`), and no jump of an enemy ship starts or ends inside it:
  - a ship inside sent to another system flies at its own speed to the field's boundary, at the
    point facing the route's next system, then charges and jumps along **any** route; the order
    stays one order, the simulation runs the legs;
  - a jump aimed inside comes out at the boundary facing where the ship came from (even into an
    explored system), and the ship flies in to the point it was sent to; a voyage passing through
    crosses the field the same way;
  - when the field reaches past the system's rim its boundary is the system's edge; with several
    inhibitors the ship must stand outside all their fields;
  - enemy ships anywhere in the system charge half as long again (`charge_pct`), at the boundary
    too; several do not stack; own and allied ships are never held; destroying the inhibitor frees
    the system at once (a ship on a leg no longer needed charges where it is).

  The field grows with research at the inhibitor (owner: "first planet, then close orbit then
  system, with radiuses clearly displayed"), each in its own age and data only (`modifier` rows on
  `field_radius`):

  | Tier | Radius | Comes with |
  | --- | --- | --- |
  | planetary | 8 tiles: the planet and the orbit where ships hold over it | the building (expansion age) |
  | wider orbit | 12 tiles: the planet's orbit and its moons | **Wider Orbit Inhibition Field** (abundance age) |
  | solar | the whole system: its boundary is the system's edge | **Solar Inhibition Field** (galactic age, after the wider orbit) |

  Until task 257 a held ship could leave only back along the route it arrived by. Ships built in
  the held system had come by no route, so every destination was refused; when an enemy who shared
  the owner's planet built an inhibitor there, the owner's ships could not leave at all, and the
  refusal was a small event line that went unnoticed. That rule was dropped for the edge rule.
  Each field is a faint ring in the owner's colour (red for an enemy's) about its planet in the
  system view, the solar field the ring at the rim; its hover names it ("Jump inhibitor field
  (Romans): wider orbit, 12 tiles"). The star map's six-sided ring and its hover name the field
  ("Romans (2) hold a 12-tile field around Sol III (wider orbit) with a jump inhibitor"). The
  first time the person's ships fly out of, into or through an enemy field a notice opens with
  what it means and what to do (`hud.md`, "The jump inhibitor notice").
  Since task 104 (owner, 2026-11-19) it also strikes an enemy ship that jumps into its system,
  once, on arrival: since task 111 only one whose jump is aimed near the inhibitor's planet, within
  12 tiles of it (`et_inhibitor.arrival_radius`: the planet's orbit and its moons, not the system
  as a whole; the owner: "the adversary will still be able to jump inside the system but further
  away from the planet(s) with inhibitor(s)"), so a ship sent to the edge or beside another planet
  is spared; since task 257 the blow lands where the ship comes out, at the field's boundary. The
  blow is a fixed 1 000 hit points (data: `et_inhibitor.arrival_damage`) that
  destroys the light hulls (space freighter, corvette, survey ship) and leaves the line ships hurt
  but alive (frigate and transport with a quarter to a third, cruiser and carrier half, battleship
  72 %). Ships built there, or already there when it is completed, are not struck; craft aboard
  a carrier are sheltered (only the carrier is struck; if it dies they go down with it). The strike
  flashes where the ship arrived, the event line says "Jump inhibitor at X struck 3 arriving
  ships: 1 destroyed", and the hover over the held system says how hard it strikes. Its answer is
  what destroys a building: bombardment by the line ships that survive the blow, or troops landed
  by a transport (1 500 hit points, it survives).
- **Jump detectors (task 118).** The **Deep Space Tracking Station** (`bld.jump_detector`, fusion
  age, 2 × 2, placed as the inhibitor is: own territory, plain ground; one per city's area) tells
  its owner when ships of a player not allied with it jump into its star system: "Foreign ships
  entered the Sol system: 3 ships of Romans (2)". It comes before any starship of the player's own,
  because another race may reach the home system first. The ships are shown on the star map and
  in the system for 10 s (`alert.marker_ticks`) though nothing else sees them, and a pulsing amber
  ring marks where they came out. Several detectors give one line. From the starfaring age the
  spaceport research **Survey Sensor Array** turns the survey ship into a sensor picket: one
  standing still in a system's plane (no orders) sees arrivals within 40 tiles of it
  (`et_detector.radius`) and raises the same alert. Detection changes nothing in the game but
  what the player is told and shown. The station's first model: `img/118-detector-model.png`
  (`bld.jump_detector@fusion`, for the owner's review).
- **Interstellar trade.** From the age of abundance (**Interstellar Trade**), a space freighter
  runs a route to an own or allied city in another star system: lift off, charge, jump (to the
  partner's planet once its system is explored, to the edge the first time), cross, land,
  deliver, and back; it pays by the whole path's length (still measured edge to edge).

Screenshots (scripts `tasks/70-*-script.txt`, universe seed 1, `--ai none`):
`img/jump-fleet-charging.png` (a fleet at the edge, amber charge rings filling),
`img/jump-charge-card.png` (one ship: "Charging jump to Tarf: 3 s"), `img/jump-fleet-in-transit.png`
(the fleet on its way after the charge), `img/jump-chart-before.png` and `img/jump-chart-after.png`
(a first voyage: the minimap's stub becomes a route, "Route charted between ..."),
`img/jump-routes-sensors.png` and `img/jump-routes-survey.png` (the star map with Enhanced Sensors
and with Automated Route Survey), `img/jump-interstellar-trade.png` (a freighter's route card:
"Gamma Canis Minoris → Tarf, 1 jump (1 to chart)"), `img/jump-inhibitor-refused.png` (a route
refused under an enemy inhibitor before task 257, the boundary at the rim, the help line) and
`img/jump-inhibitor-star-map.png` (its mark), `img/jump-inhibitor-model.png` (the first-look model).

### Big starships on the planet (task 72)

- **Size.** In the planet view every starship is drawn two to three times its own size, in
  orbit and landed (survey ship 2×, corvette 2.1×, frigate and freighter 2.3×, transport
  2.4×, cruiser 2.6×, carrier 2.8×, battleship 3×): a landed transport is about 8 tiles long,
  a battleship in orbit about 22. Its pick box, ring, health bar and the hand-over to the
  system view all use that size. Orbital craft stay three times their size in orbit.
- **Landing.** A landed ship covers the ground under its hull (a disc of its drawn half
  length). That ground may not hold a building or a mountain; it may be forest (the ship stands
  on the trees) and it may be water in part, as long as a fifth of it is ground. Troops come
  out round the hull and board at its edge.
- **Hover height.** Ships hold over a planet at 8 tiles plus 0.6 of their drawn length (a
  survey ship about 12 tiles up, a battleship about 26); where a smaller ship of another class
  holds under a bigger one, the bigger one rises above it, so a mixed fleet over one point
  stacks in height, smallest lowest; ships of one class over one point spread sideways by their
  size. Presentation only: the simulation keeps the ground point, and ground fire is measured
  to it.
- **Freighters.** Select a space freighter (or a caravan) and press **Trade route**: the help
  line says what to pick ("Pick a city on another planet of this system", or also another star
  system once Interstellar Trade is researched), the cities it could trade with are ringed in
  gold, and hovering any other city says why not (the same planet, no city of yours where the
  freighter is, another system before Interstellar Trade). Click the city. The card then shows
  the route ("Route: City 1 → City 3, +188 per trip"), every system on an interstellar path,
  and the next leg ("Next: land beside City 3"). The freighter lifts off, flies to the other
  planet (charging and jumping along the routes if it lies in another system), lands beside
  the city and is paid on arrival, then goes back.

Screenshots (scripts `tasks/72-*-script.txt`, universe seed 1, `--ai none`):
`img/big-ships-over-city.png` (every class over the city, stacked smallest lowest),
`img/big-ships-stack.png` (the same fleet at the globe's edge, seen from the side),
`img/big-ships-landed-forest.png` (a landed transport standing on forest),
`img/big-ships-freighter-coast.png` (a freighter landed half over the sea beside a coastal city),
`img/big-ships-morph.png` (the hand-over from orbit to the system view at 10, 12 and 14 wheel
steps), `img/trade-route-button.png` (the armed Trade route button and its hint),
`img/trade-route-refused.png` (the pointer on the home city: "No trade route to City 1: the
same planet as the freighter"), `img/trade-route-card.png` (route, pay and next leg) and
`img/trade-route-path.png` (an interstellar route: every system on the path).

### Automated colonies (task 73)

- **Founding.** From the abundance age, with the city's research **Automated Colonies**, citizens
  and worker drones build an **Automated Colony** (5 × 5) on plain land anywhere outside other
  players' borders, on any planet where one of them stands, at least the city spacing from every
  city. It is a city for borders (24 tiles), supply and its economic radius (16 tiles), and it
  can be captured, but it does not count towards the city limit and trains no citizens.
- **Its governor.** Once it stands, the colony builds its own sites, where it stands, inside
  its economic radius: up to five automated farms, five automated woodcutter camps (by the forest)
  and five Automated Research Labs, one after another, paid from its owner's stores, rebuilt when
  destroyed. An automated farm or camp costs 200 metal and 100 timber, a lab 300 metal and 150
  knowledge; when the owner cannot pay, the governor waits and says so. The governor works for
  people and computer players alike, through ordinary orders
  (`docs/computer-player.md`, "Automated colonies and their governors").
- **Wealth.** 30 wealth a period (30 s), plus a tenth of what its sites produce by themselves:
  120 a period with all fifteen standing.
- **The panel.** Selecting the colony shows each kind against its cap ("Farm 5/5 · Camp 5/5 ·
  Lab 3/5") and the governor's state ("Governor on: building Lab", "needs 200 Metal", "Governor
  paused"); its Order tab has the **Pause governor** / **Resume governor** switch, and its Build
  tab lets the player place a site of the three kinds by hand.
- **The lab.** The automated university is now the **Auto Lab** (`bld.auto_lab`; named the
  Automated Research Lab with task 73, renamed by the owner on 2026-11-17). A
  university still becomes one through the lab's upgrade research; and once Automated Colonies
  is researched a lab may also be built directly beside any city, one per city (owner,
  2026-11-17), while in a colony's area the governor builds five. **The survey ship** has a line of its own: the spaceport trains it beside the
  corvette in every age from starfaring on (from expansion since task 155).

Screenshots (universe seed 1, `--ai none`, `--sun fixed`, scripts `tasks/73-*-script.txt`):
`img/auto-colony-sites.png` (an automated colony on Gamma Canis Minoris I, the planet next to
the home world, with the fifteen sites its governor placed and built: labs, farms, and the camps
by the forest; the card reads "Farm 5/5 · Camp 5/5 · Lab 5/5", "Governor on: every site
stands"), `img/auto-colony-panel.png` (the same colony with the seed's prices and only the start's 500 of
each resource: a farm and a camp built, "Lab 0/5", "Governor on: needs 200 Metal", the Order tab
with the Pause governor switch in slot D),
`img/auto-lab-city-and-colony.png` (an Automated Research Lab beside the home city and, east of
it, a colony on the home planet with the five labs its governor built) and
`img/survey-ship-beside-corvette.png` (the spaceport's training grid in the starfaring age: the
survey ship in slot Q beside the corvette in W, one trained and the corvette queued). Model
sheets: `img/model-auto-colony.png` (`bld.auto_colony@starfaring`) and
`img/model-auto-lab-alternative.png` (`bld.auto_university@automation~lab`, the alternative lab
look, a review candidate no match draws).

### Orbital bombardment and ground batteries (task 75)

The owner (2026-11-17): a few rounds from a frigate, cruiser or battleship flatten a city and
its surroundings, units included, though some may survive; the defender has ground batteries
that keep the ships at bay; and it must be spectacular.

- **Area volleys.** From the frigate up a starship's bombardment is a kinetic strike with a wide
  blast: the struck target takes the full hit and everything of the enemy within the blast on
  the ground takes a share falling from the full hit at its centre to nothing at its edge
  (measured to a building's footprint and a unit's edge). Kinetic damage breaks buildings (three
  times as hard) and spares what is small and moves (half against people and plate, four tenths
  against vehicles): soldiers near the centre die, those at the edge, or in vehicles, can
  survive. Aircraft above the blast are untouched. The corvette stays light; the orbital
  bomber, which the carrier takes along, strikes a smaller blast; the survey ship has none.
  Numbers in `database.md`, "Orbital bombardment".
- **A town levelled.** One frigate or cruiser levels a whole town of its age (the city and one
  of every building around it, 25 buildings over 18 tiles) in five volleys, the battleship in
  three; the first volley knocks out the city. While an enemy that bombards holds the orbit over
  a city's radius, its owner cannot restore it; ships alone never take it.
- **Ground batteries keep ships at bay.** The battery reaches 20 tiles up to a ship's ground
  point, farther than any bombardment (14 at most), hits a ship for half its hit points and
  stands four direct volleys of a frigate: two batteries brought down all three frigates sent
  against their city before these could level it (`tasks/75-battery-script.txt`). What answers a battery is on the ground: it cannot
  fire at troops, so a landing out of its reach takes it.
- **Ships in orbit fight back.** A ship told to hold an orbit now fires on what comes into its
  reach, as an idle one does.
- **What is seen.** The volley's beam glows from orbit to the ground; the impact is a white dome
  of light with a column reaching back up, secondary bursts around it and a shockwave ring that
  runs out to the edge of the blast; a fireball rises into smoke and debris flies; the ground
  is scorched black for a few seconds, until the stains of what the volley destroyed take over
  (task 80, below). A building that falls sinks into its foundations in a cloud of dust and its
  ruin burns, its rubble lying on its stain; a knocked-out city stands as a ruin, its model
  cut low; badly damaged buildings burn and smoke. From the system view a volley is a flash on
  the planet's globe.
- **Computer players** bombard the cities of other planets with their strike fleet, fire on
  batteries first, then cities, then what is nearest; wait for two more warships per known
  battery before striking; and build two batteries per city of a planet they see bombarded
  (`computer-player.md`, "Bombardment and batteries").

Screenshots (scripts `tasks/75-*-script.txt`, `--universe --players 2 --ai none --seed 1
--sun fixed`): `img/bombard-before.png` (the town forty tiles east of player one's city, a survey
ship above it), `img/bombard-impact.png` (half a second after one frigate's first volley: the city
knocked out, the shockwave ring running out, the flash, the buildings around sinking and burning),
`img/bombard-survivors.png` (three and a half seconds later: every building in the blast fallen
and burning on scorched ground, the city a ruin, the two soldiers at the edge still standing),
`img/bombard-after.png` (36 seconds later: the levelled town, the scorch fading),
`img/bombard-battery.png` (two batteries firing up at three frigates sent against their city,
two of them nearly down) and `img/bombard-system-flash.png` (the first volley seen from the star
system: a flash on the home planet).

### Stains on the ground (task 80)

The owner (2026-11-17): destroyed buildings and units leave a stain on the ground proportional to
their stature, which dissipates after a few rotations of the planet; only destroyed buildings,
not demolished ones, leave a stain and debris.

- **What leaves one.** A building or unit on a planet that lost its last hit points: in combat,
  under bombardment, or spent by its own attack. A building its owner pulls down,
  an upgrade, boarding, a ship in orbit or in space, and the passengers of a carrier leave none;
  a city is struck down and captured, never destroyed, so it leaves none either.
- **How large.** A building's stain reaches 0.6 × its footprint diagonal (3.4 tiles for a farm or
  barracks, 6.8 for a spaceport); a site under construction leaves that times how far it was
  built. A unit's is 2.5 × its collision radius (0.625 tiles), a landed ship's its landing
  radius; the views widen a unit's mark to 0.65 × the longest extent of its model, so a tank
  marks more ground than a soldier.
- **How long.** `world.stain_days` (6) rotations of `world.day_ticks`: 30 game minutes. It keeps
  most of its strength for two thirds of that and fades out in the last third; a building's
  debris weathers and settles into the ground with it. A surface keeps at most
  `world.stain_cap` (2 000); past it the oldest goes.
- **What is seen.** Soot darkest at the centre, ash flecks, churned earth towards a ragged rim
  that differs from stain to stain; a building's stain is strewn with low broken pieces in the
  colours of its model and a few in its owner's, some charred. The stain is laid on the ground
  itself (it follows the relief and stops at the water), under units, buildings, trees and
  shadows, and is lit by day and night like the ground. Overlapping stains darken the ground
  towards the soot's colour, never black. A player sees a stain only where the player has vision
  now.
- **State.** Stains are part of the match: hashed (once there are any) and saved (save format
  9), so a loaded match looks the same; nothing in the simulation or the computer players reads
  them. Details in `database.md`, "Ground stains".

Screenshots (scripts `tasks/80-*-script.txt`, `--universe --players 2 --ai none --sun fixed`,
seed 1 unless named): `img/stains-battlefield.png` (the town of task 75 with a fort, bombarded by
a frigate, 100 seconds in: the stains of the farms, barracks, factory, market and the soldiers
and tanks that fell, the buildings' with their debris; the struck-down city and the fort out of
reach still stand), `img/stains-soldiers-tanks.png` (two soldiers' small stains beside two tanks'
larger ones), `img/stains-half-faded.png` (the same place at 21 game minutes, after a time skip
at a hundred times the speed, about seven tenths through the stains' life: the soot pale, the
debris weathered, low and fading with it, so the debris never outlasts its mark), `img/stains-gone.png` (at 32 minutes, past the life of the last
stain: the ground clean), `img/stains-night.png` (the battlefield at night, `--sun midnight`),
and `img/stains-shore.png` with its enlarged part `img/stains-shore-detail.png` (seed 2: a
barracks of player one destroyed on the shore by a frigate of player two, its stain ending at
the water, and the round marks of the citizens killed beside the city).

Frame time (`--bench 40 --size 1600x900`, `tasks/80-bench-script.txt`: nine warships levelling a
town of 15 buildings and 167 soldiers and tanks, about 180 stains on the ground while it
measures; Intel HD 530): 0.0.76 47–48 fps presented, frame 7.7 ms; with the stains 40–42 fps,
frame 7.1 ms (the frame time is the render thread's; the soot's fill on the GPU costs the
presented frames). Rewriting the stain meshes when the stains in view change took 1.6–3.2 ms
with 180 stains (two rewrites in the run).

### Aircraft in the air, on the ground (task 123)

Task 119 adds the rotorcraft (attack helicopters, gunship helicopters, hover gunships) to the
same two planes. They need no simulation code: an airborne aircraft with no order already holds
its place. Two tags (`hover`, `low_flight`) only change how it is drawn: it hangs where it is
instead of circling, and the hover gunship hangs lower (`rom-render` `Hover`).

Biplanes, fighters, jet and drone fighters, interceptors and the three bombers have two planes
of action, like the orbital craft have the air and the orbit: the **ground** and the **air**
above their planet. They never reach orbit by themselves; that stays the orbital craft's.

- **In the air** (as before task 123 in the simulation): they fly over everything and only
  weapons that hit the air reach them. They are drawn at a flight height of seven tiles over
  the ground under them (their underside), about where the orbital craft hold over a planet and
  well above the rooftops, bigger aircraft a little higher (half a tile per tile of length),
  rising further over a building taller than that, with their shadows on the ground. Idle in the air they stay up and are drawn circling their
  spot (presentation only).
- **On the ground**: a landed aircraft stands on its tile, drawn on the ground. It cannot fire;
  ground weapons reach it, and anti-air still does. When an enemy it can hit comes into sight
  it scrambles (takes off, then attacks) as its stance says, like any idle unit. Ground units do not walk round it (it blocks nothing, less than a small vehicle).
- **Taking off and landing** take the type's `takeoff_ticks` (60 for the biplane to 100 for
  the strategic bomber). Taking off it rolls three tiles forward along its heading, faster and
  faster, while it climbs; landing it glides the last three tiles onto its spot, slowing as it
  comes down. Meanwhile it is hit as if landed and cannot fire.
- **Orders.** **Land** (Order tab, hotkey S) arms a pick: click open ground and the selected
  aircraft each land on a free tile near it, their wings clear of each other and of every
  building (the reach of the drawn model and half a tile);
  click an own airfield and they park on the ground beside it (its footprint holds the hangar
  and the tower); press Land again to land them where they are. Right-clicking an own airfield
  sends them to park beside it too. **Take off** (hotkey A)
  sends landed ones up where they stand. A move, attack, attack-move or patrol given to a landed
  aircraft takes off first and then carries out the order. Stopped in the middle of a take-off,
  an aircraft settles back down.
- **New aircraft** come out of the airfield landed beside it, on the nearest free spot, and
  take off for their rally point if it has one. Computer players never land aircraft; theirs
  take off with their ordinary orders (rally, guard, attack) or scramble at an enemy.
- **Drawing.** The aircraft models are built flying (their fuselage stands well above the
  model's origin); the view lowers each by the height of its underside (`ModelRef::floor`), so
  a landed aircraft rests on the ground and an airborne one flies at its flight height. Airborne
  aircraft are in the shadow pass like every model; seven tiles up their shadows fall well away
  from them along the light (about six tiles under a high sun, ten under `--sun low`, a fixed
  light some forty degrees up from the east), thin and soft on the grass at the shadow map's
  resolution. Pictures (`tasks/123-aircraft-script.txt`, `--sun low`):
  `img/123-jets-airborne.png` (three jets of each player fighting above the rooftops at the
  south of a city, their shadows on the grass to the lower left, four more aircraft on their way
  to the airfield) and `img/123-jets-landed.png` (two jets and two strategic bombers parked
  beside the airfield, wings clear of the hangar and tower).

### Orbital craft, carriers and ground batteries (task 58)

The airfield trains **orbital fighters** and **orbital bombers** from the
starfaring age (`age.expansion` since task 214, with the frigate that answers them). Since task 213 (issue #217) they come out landed beside the airfield, as
the other aircraft do since task 123, and stand there as landed aircraft do (a ground target
that cannot fire). Any order that moves them or makes them fight (move, attack, attack-move,
patrol, boarding a carrier, Climb to orbit) takes them off first: over their `climb_ticks`
(the schema keeps `takeoff_ticks` for the other aircraft) they climb into the air, rolling
three tiles forward along their heading like a jet; on the ground they never move otherwise.
In the air they are drawn at a jet's flight height, circling while idle; they do not land
again from the air.
**Climb to orbit** (or `lift`) takes them up to their planet's orbit by
themselves, drawn climbing from their flight height. In orbit they sit beside the ships there: fighters
engage ships and craft in orbit (and aircraft while in the air), bombers strike
ships in orbit and, like a starship's bombardment, the ground below. **Land**
(since task 68; right-click moves them within the orbit) brings them back down
into the air below them. They
never leave that orbit on their own: the **carrier** (spaceport, starfaring age since task 214)
takes ten craft aboard — they board it in the orbit of their planet, climbing
first if they are in the air — carries them between planets and systems, and
**Launch craft** sends them out into the orbit it holds. The transport and the
other starships take ground units only; the carrier takes craft only (container
tags).

The **ground battery** (starfaring building; built from fusion since task 155) fires on enemy ships and craft
orbiting above it within fourteen tiles of their ground point (twenty since task 75), so it shoots at
a carrier descending onto ground near it all the way down; the laser battery
fires up as well, less accurately. Shots between the ground and orbit, and
between craft and ships in orbit, are drawn as orange tracers.

### Carrying, landing and colonies (task 54)

Starships carry ground units: the **transport ship** (starfaring age, built from fusion since task 155; unarmed)
takes twenty population, every other starship one or two squads. Units board
by walking up to a ship that has landed (since task 68 only then: a ship in
orbit takes nobody aboard and sets nobody down). Selecting a carrier lists who
is aboard (portraits, as workers inside a building) and its load ("Garrison 3 /
20"); **Unload** sets them down beside a landed ship.

To land, select a carrier in orbit, move it within its orbit above open ground
(right-click) and press **Land** (task 68; the right-click landing of task 54 is
gone): any buildable ground tile without a building, outside every enemy city's
economic radius. The ship descends for `space.land_ticks` (drawn coming down from its
orbital height), lands, sets everyone down on free tiles around it and stays
as a landing zone: units can walk up and board it, right-clicking ground with
it selected sends its passengers there, and **Lift off** returns it to orbit.
On the ground it can be shot by surface weapons.

A planet that is not generated yet is generated when a ship is ordered into
its orbit (as when the camera first visits it), so the ship can enter orbit
and land. Workers set down on a planet where their player has no city may
found one outside any border (never inside another player's); it grows its
own borders, economy and production, and the planet becomes part of the
player's territory. Troops set down there fight with the normal combat and
capture or raze cities as on the home planet; the conquest victory counts
every unit and city, aboard or not. The system view rings each planet with
cities in its owners' colours, and the star map rings each system with them.
Pressing the focus key on a ship that orbits a planet whose globe is not shown
flies the camera down to that planet.

### Jetpacks and drops from orbit (task 169)

From the Spacefaring age (10) foot soldiers with the barracks' Jetpacks jump up to six tiles at a
time, every twenty seconds: over walls, gates, water and cliffs, onto free land. A standing
shield field blocks the air above its line too, so no jump crosses it. In the jump the soldier is
in the air: anti-air hits it, ground weapons do not, and it cannot fire. From the Starfaring age
(11), with Orbital Drop, a ship in orbit drops the infantry aboard onto visible open land of the
planet below within thirty tiles of the point under it, without landing; they fall for four
seconds, in reach of anti-air and the planet's ground batteries. Without the research a ship
lands first, as before. Rules and numbers: `database.md`, "Jetpacks and orbital drop".

### Buildings that lift off (task 170)

From the Spacefaring age (10) a production or military building fitted with its line's Lift-off
Engines (researched at the building) lifts off: its queue pauses, it rises on four engines and
flies across its planet at a tile a second, on the air layer where anti-air can hit it, and lands
where its footprint passes the placement check of construction, turned as the player chose;
units under it are moved aside, and its queue resumes. From the Starfaring age (11) it may climb
to its planet's orbit, cross the system's plane at 1.3 tiles a second (half a transport) to another
planet's orbit and come down there, landing only where its owner has a city or nobody has one; from
the Age of Galactic War (13) it also jumps along routes to other stars under the jump rules of ships
(the charge, inhibitors, the cluster tier), never below half its hit points (task 170b). In orbit
and in space it is a target for space weapons, as a ship is. Rules and numbers: `database.md`,
"Buildings that lift off".

### What a star system looks like (task 56)

- **Orbits grow geometrically.** The generator spaces orbit slots from the
  star outward, each 1.4 to 1.9 times the previous (seeded), the innermost
  at about 1500 to 2000 system units. Habitable planets take the slots in
  order of size, small ones near the star and large ones far out. The
  simulation still lays the plane out within 240 tiles of the outermost
  orbit, so the inner planets lie 35 to 90 tiles from the star.
- **Belt and moons.** Resource bodies are either **moons** (about 40 %,
  at most two per planet) or **belt bodies**. A moon lies 10 to 12 tiles
  from its planet along the planet's orbit radius, at a fixed 0.6 degree from
  its angle; belt bodies share one slot's orbit with a spread of one sixth of
  its radius, and every belt body keeps at least 1.4 degrees from any other
  body's angle. The renderer tells a moon from its angle and radius alone (no
  parent column exists); claim range (3 tiles) never reaches a neighbour.
  Every home system gets the same planets, belt slot and moons; only the
  radii and angles differ.
- **Proportions in the system view.** The disc holds 12 000 system units;
  the star is 600 and a median planet 300 units in radius (a thirtieth to a
  fiftieth of the disc, instead of a tenth). Resource bodies are drawn far
  larger than true (owner, task 69): 85 + 20 × size units in radius (105 to
  145, a third to a half of a median planet, always under the smallest
  planet's 150). Orbit radii keep their ratios
  (linear map from the generator's units to the frame). A moon is drawn on a
  small ring about its planet, a few planet radii away, not at its true
  distance; a second moon's ring is wide enough to clear the first. Rocks
  that would touch another body are turned along their ring (about the star,
  or a moon's about its planet) until 60 units apart: presentation only, the
  simulation's positions and claim range do not change. On screen every body
  has a floor by kind out in space: a star 12 pixels in radius, a habitable
  planet 8, a resource body 65 % of the smallest planet drawn at that moment
  (so at whole-system zoom a rock is a small body beside the planets, never a
  dot); from the ground every body is a small disc of at least 2.5 pixels.
  The layout keeps bodies apart at the size they are drawn at whole-system
  zoom on a picture 720 pixels high (56 units a pixel, `PlacedBody::room`);
  zoomed out farther a body is never drawn wider than that room, so it
  shrinks with the system instead of running into its neighbours. Below 6
  pixels a body also wears a soft halo. Hover, double-click and the claim,
  colony and hover rings use the drawn size. Orbit rings are faint one-pixel lines: one per planet, one
  small ring per moon, one through the middle of the belt.
- **Zoom.** The planet-to-system hand-over is unchanged (the planet is drawn
  with `HOME_PLANET_RADIUS`); the whole system now fits at 48 000 units of
  camera distance, four times as far, which adds about 1.4 to the log
  distance (seven wheel steps in space), and the star map hand-over keeps
  the system at the same size on the map.
- **Resource bodies say what they hold.** Each is tinted with its resource's
  colour, has the resource's HUD icon beside it at every zoom of the system
  view and a coloured dot on the minimap. The tooltip reads
  "Tar Moon · Oil +42 / 30 s" and "Unclaimed" / "Claimed by you" / "Claimed
  by player N" / "Contested"; the yield is what `World::body_yield` reports
  (the node's income with the player's modifiers, the same term the economy
  pays), the state `World::body_claim`. The event line says "Tar Moon
  claimed: Oil +42 / 30 s", "Tar Moon lost" or "Tar Moon contested", and the
  card of a ship holding a claim says "Holds Tar Moon: Oil +42 / 30 s".

### Five zoom levels (task 162)

The owner (2026-11-26): "zooms are in order of magnitude of the coverage: planet / system /
cluster -> we see individual stars / quadrant -> we see individual clusters / galaxy -> we see
individual clusters", and in the system view "we cant even glimpse at 2 solar systems with inner
plannets ... on the same screen". The catalogue's stars are grouped into star clusters of a few
systems each (`database.md` "Star catalogue", "Star clusters"), and beyond a system the zoom
shows them in three more levels, each nested in the next as before ("Rendering notes"). The
code is `rom-render` `galaxy.rs` (where systems stand) and `zoom.rs` (the ladder).

| Level | Shows | Positions |
| --- | --- | --- |
| Planet (surface, globe) | the surface and the globe | as before |
| System | one system's star, planets and bodies | as before |
| Cluster view | the systems of one cluster, as stars, and their routes | the stars' true 3D offsets from the cluster's centre, spread (below) |
| Quadrant view | the clusters of one galactic quadrant, each a small labelled group of stars | the galactic disk |
| Galaxy view | every cluster of the match, the four quadrants marked | the galactic disk |

These are zoom levels. The map styles Cluster, Sector, Quadrant and Galaxy are map sizes (how
much of the catalogue a match takes, "Map styles"); a Cluster match of 10–15 systems usually
spans two to four star clusters, so it has a galaxy view of its own.

- **The cluster view.** The previous star map, limited to the anchored cluster's systems; the
  3D turns, flying and the level key (F4) work as before. Each cluster is spread about its
  centre so that its closest pair stands `system_view_clearance()` = 73 500 map units apart,
  measured from the system view: at the hand-over its camera is 5 000 map units from the
  focus, which pans up to twice the system's radius (2 500 map units) from the star, so the eye
  is at most 7 500 from it; another system's own detail (planets, rings, ships) is gone below
  0.02 rad (`SYSTEM_DETAIL_GONE`), so its 1 250-unit disc of orbits must lie 62 500 units
  from any such eye; and in the plane of the focus it must lie beyond the corner of the widest
  picture (45 degrees high, 2.4 wide: 5 385 units) plus both discs and the pan. The first
  rule decides; five percent to spare. Every cluster of a match is spread to the same radius
  (the one its most crowded cluster needs: 740 000 map units for the whole catalogue, the
  Sham group with a pair 60 apart and a radius of 606), so one zoom frames any of them: the
  cluster view's widest is four radii (a system on the near side stays in the picture). Other clusters' systems are not drawn there; a route
  that leaves the cluster runs to its exit, 1.3 radii from the centre toward the other
  cluster on the disk, where that cluster is named ("to Pleiades"); a double click there flies
  into it. A ship on such a route is drawn along it, leaving toward the exit.
- **The disk.** A cluster stands at `star_cluster.x, y` (its centre's galactic longitude at its
  map distance from the Sun, the latitude dropped), 2 000 map units per catalogue unit, in the
  frame's `y = 0` plane (galactic north up). It is drawn as its stars, their offsets from the
  centre flattened onto the plane and shrunk to a fifth, with its name; its footprint (those
  stars plus 25 catalogue units of room) overlaps no other's, which the generator ensures.
  Routes between clusters are lines between their systems' places on the disk; ships ride
  them. Past the whole cluster the anchored cluster flattens onto the disk over 1.2 log units
  (about two wheel notches) while the others fade in, and the space camera's elevation eases up
  to 55 degrees (unless it is steeper), so the disk is seen from above; turning and flying stay
  free. The galaxy view draws faint lines from the Sun along longitudes 0, 90, 180 and 270
  degrees and names the quadrants I to IV.
- **Skipped levels.** A level that would show one item is skipped: a match of one system (the
  Planet and Solar styles) has the planet and the system only; a match whose systems are all in
  one cluster ends at the cluster view; a match inside one quadrant goes from the cluster view
  to the galaxy view.
- **Widest zooms** (map units): the cluster view four cluster radii; the quadrant view 2.6
  times the reach about its middle that holds nine in ten of the widest quadrant's clusters
  (the few far out are seen by panning); the galaxy view 2.6 times the reach that holds every
  cluster. Each level spans at least 0.7 log units (the disk 1.2 more). For the whole catalogue:
  3.0 million, 20 million and 43 million. A wheel notch beyond a system is a factor of 1.65 (was
  1.4), reached over one log unit past the system's hand-over: whole system to whole cluster 14
  notches, to the quadrant 4 more, to the galaxy 2 more
  (`the_wheel_crosses_the_levels_in_a_few_notches`).
- **Clicks and flights.** Double-clicking a cluster on the disk (or the exit toward it) flies
  into its cluster view, centred on it; double-clicking a system in the cluster view flies into
  it; the wheel in over a cluster enters the one whose footprint lies nearest the focus, then
  the system nearest it. Home returns to the home planet. On the disk a pick takes the cluster
  whose footprint lies nearest the point of the disk under the pointer (its distance less its
  room), so it never yields to a neighbour; tested over the whole catalogue at every level
  (`picking_never_hits_a_neighbour_at_any_level`).
- **The minimap** shows the level's content: the anchored cluster's systems and its routes' exits
  in the cluster view, the clusters as dots on the disk.
- **From the Sun** (F2) every system stands at its true direction and distance again, the
  constellations as before.
- `--view` takes `cluster`, `quadrant` and `galaxy` (`starmap` is the galaxy view); the script
  command `visit star:Alpha_Centauri` flies to a named star's system.

Screenshots (release build, `--universe --zoom-all --ai none`, seed 1, scripts
`tasks/162-*-script.txt`): `img/162-cluster-view.png` (a Galaxy match, `--view cluster`: the
Rigel group's five systems, routes leaving to the Meissa and Mintaka groups),
`img/162-cluster-view-cluster-style.png` (a Cluster-style match: the Algol group's three
systems), `img/162-quadrant-view.png` (Galaxy, `--view quadrant`: quadrant III about the home
cluster), `img/162-galaxy-view.png` (Galaxy, `--view galaxy`: every cluster, the quadrants
marked), `img/162-wheel-strip.png` (0 to 30 notches out from the home system view of a Galaxy
match: the system, the cluster view, the cluster flattening onto the disk, the galaxy) and
`img/162-alpha-centauri.png` (Alpha Centauri's system view near its widest, before the hand-over:
no other system on screen; its bodies are hidden, it is unexplored).

Presentation only: routes, lengths, travel, homes and fairness keep the true 3D positions.
Since task 163 the jumps and the homes read the clusters (below).

### Jumps between clusters, and fair home clusters (task 163)

The owner (2026-11-26): "The alternative is to tie jumps between clusters to a later age is a
good idea", and on the size of the clusters: "I'd use 3 to 7 systems but mind that it could
impact planet choices for 8 players game ( even though we can resolve that with more habitable
planets per star system when te number of planets in a cluster is low )".

- **The tier.** A fourth map scale, `galactic` (rank 3), holds the Age of Abundance, the Age of
  Galactic War and the Galactic Federation (`database.md`, "Space tiers"). The interstellar tier
  (rank 2, the Starfaring Age) jumps along a route only when both its systems lie in one star
  cluster; the galactic tier jumps along every route. A system without a cluster (the celestial
  home, flat and test worlds) counts as being in every cluster. The rule reads the rank
  (`rom_rules::JUMP_RANK`, `CLUSTER_JUMP_RANK`), never an age key.
- **Where it holds.** `World::jump_allowed`. A travel order (given now or queued) whose voyage
  needs a jump between clusters is refused with `SimError::ClusterClosed`, and the order panel
  says "Other clusters open in the Age of Abundance" (the age named from the rules). The path a
  ship takes (`World::travel_path`) keeps to the jumps it may make, so inside a cluster a ship
  goes the long way round rather than through another cluster; freighters on an interstellar
  trade route, transports and survey ships travel by the same path, and a trade route into a
  closed cluster is refused the same way. `World::route_plan` is the plan of a voyage: the
  travel path when the player may go, else the shortest path cut after the last system it may
  reach, so a plan into a closed cluster stops at the edge of its own.
- **What a player sees.** The camera's widest level follows the tier (`rom-app`
  `universe_view::max_level`, the zoom cap of `rom-render` `zoom.rs`): the planet up to the
  interplanetary tier's own system; the interstellar tier reaches the cluster view of its home's
  cluster, with the ends of the routes that leave it (named after the cluster they lead to), but
  no flight or double click takes the camera into another cluster (`ZoomCamera::reaches_group`);
  the galactic tier opens the quadrant and galaxy views. `map_scale.max_zoom_out` (60, 160, 240,
  320 tiles) is unchanged in meaning and still unread by the code. On reaching a tier the event
  line says how to see it: "New reach: the stars of your own cluster ..." in the Starfaring Age,
  "New reach: the other star clusters ..." in the Age of Abundance, whose story now tells of jump
  drives crossing to the other clusters.
- **Home clusters.** A player's home cluster is the systems of its home's star cluster joined to
  it by routes inside that cluster: everything its ships reach until the Age of Abundance. The
  generator (`rom-mapgen`) places homes only in star clusters of which the region holds at least
  three systems, and a layout whose home cluster has fewer than three
  (`HOME_CLUSTER_MIN_SYSTEMS`) is drawn again, as the other fairness checks are. Each home
  cluster must hold, per home in it, its share of habitable planets besides the homes and of
  resource bodies: two systems' worth of the style's contents at the middle of its ranges
  (`SHARE_SYSTEMS`), never more than the region holds per home (`cluster_share`). And per home,
  every home cluster holds at least 80 % (`FAIR_VALUE_PCT`) of the richest home cluster's
  planets and resource-body income. A cluster short of either gets planets and resource bodies
  in its systems other than the homes, one at a time to the one holding fewest, up to twice the
  style's per-system maximum; a topped-up system lays its resource bodies in a belt beyond its
  outermost planet. They are generated before play, from a generator of their own (the other
  systems keep what they had), and recorded in `Universe::top_ups`. `Universe::home_shares`
  carries each home cluster's systems, homes, planets, bodies and income, and `fairness` checks
  them. Solar and Planet (one system) have no home cluster to check.
- **Proof** (`rom universe --check-seeds 1..50`, release build, separate worlds; two players are
  two races, four and eight players three, so two or three homes). Every universe fair; layout
  attempts used, mean and most:

  | Style | 2 players | 4 players | 8 players | Universes topped up (2 / 4 and 8) | Planets and bodies added (2 / 4 and 8) |
  | --- | --- | --- | --- | --- | --- |
  | Cluster | 2.4, 9 | 15.5, 43 | 15.5, 43 | 34 / 48 of 50 | 73 + 116 / 159 + 289 |
  | Sector | 3.8, 16 | 12.8, 77 | 12.8, 77 | 47 / 49 | 78 + 178 / 154 + 564 |
  | Quadrant | 4.0, 12 | 14.6, 72 | 14.6, 72 | 46 / 50 | 97 + 123 / 202 + 450 |
  | Galaxy | 5.0, 15 | 12.8, 45 | 12.8, 45 | 43 / 50 | 92 + 90 / 305 + 683 |

  Eight players dealt over eight home systems (`--homes 8`, `plan_universe_dealt`) pass the
  cluster rules but not the earlier checks (resource value within two routes, the two shortest
  routes) in any style: the generator still does not fit eight separate homes fairly.
- **Computer players** (`rom-ai` `fleet.rs`) count as reachable only the systems joined to their
  home by routes they may jump, so the navy, the claims and the colonies stay in the home
  cluster until the Age of Abundance and spread over the others after it. `rom ai-match --seed 3
  --universe --style map.sector --start-age age.expansion --research-speed 10 --players
  balanced,balanced,balanced --ticks 40000` (every player starts in the Starfaring Age with its
  research done and a rich stock): the three reach the Age of Abundance at ticks 14 681 to
  14 683; before it their cities and ships stand in 3, 7 and 3 systems, all of their home
  clusters, and no voyage is refused for crossing to another cluster; after it they leave the
  home cluster at ticks 15 361, 16 281 and 16 461 and stand in 10, 13 and 12 clusters by tick
  40 000 (hash ffef264c7021259c, twice). The test
  `computer_players_keep_to_their_cluster_before_the_galactic_tier` checks the first part.
- **Screenshots** (release build, scripts `tasks/163-*-script.txt`): `img/163-refused-jump.png`
  (a fleet in the Starfaring Age sent to the nearest system of another cluster: "Other clusters
  open in the Age of Abundance"), `img/163-galaxy-8-players.png` (an eight-player Galaxy match,
  `--view galaxy`: the three home clusters named in their players' colours) and
  `img/163-abundance-dialog.png` (the Age of Abundance's dialog and its story).

### Moving between levels (task 53)

One orbit-style camera serves the planet, the star system and the star map:
a focus point, a heading, an elevation and the distance. Every level answers
the same input (task 74):

| Input | Planet | System | Star map (task 79) |
| --- | --- | --- | --- |
| Wheel | zoom, one gliding step per notch | zoom toward the point under the cursor | dolly along the pointer's ray (toward the star under it) |
| Middle drag | turn the globe under the camera | turn: orbit the camera about the focus (left–right the heading, up–down the elevation) | turn freely about the camera's own axes, all the way over |
| Shift + middle drag | turn the heading | pan (the plane follows the pointer) | pan in the screen plane (the point under the pointer follows it) |
| Arrows | pan | pan, relative to the heading | fly forward, back and sideways |
| Shift + up / down | pan | pan | fly up and down the screen |
| Pointer at the edge | pan | pan | fly sideways, up and down |
| F4 | — | — | turn the camera upright again |
| F6 | fly to the celestial home (task 76), wherever the star map is open | the same | the same |
| Double-click | — | fly to a planet, star or system | the same |
| Home | home view | fly back to the home planet | the same |
| Space / Shift + Space | fly to / follow the selection | the same, at the level it is seen at | the same |

- **No seams.** At the planet's hand-over the space camera takes the planet
  camera's exact pose (carried into the system frame), so the picture goes
  on unbroken (since task 57 nothing is cross-faded at all: one camera, one
  scene, below); above it the view eases to the plane's own pose
  (heading kept, no roll). The star map starts from the system camera's exact
  pose, and the two frames meet exactly at their hand-over; from there the
  star-map camera is free (task 79). Zooming
  out and back in without other input returns the planet camera to where it
  was; a turn made in space turns the planet camera about the planet's axis.
- **Zooming in lands where you look.** Over a body, the wheel anchors on it
  (keeping the picture) and comes down to it; a loaded planet is entered,
  another habitable planet is asked for and entered once its globe is
  loaded. Past the star map's hand-over the wheel enters the system nearest
  the focus. Visiting another system is: zoom out, pan, zoom in.
- **One way to turn (task 74).** The middle button turns the view at every
  level and Shift + middle does the other job. The setting "Middle drag: turn /
  pan" (`--middle-drag pan`, launcher "Camera and light") swaps the two
  everywhere. Turning moves the eye about the focus, never the focus about the
  eye: dragging right swings the camera so the scene follows the pointer (near
  side right), dragging up lowers the eye toward the plane. "Invert horizontal
  turn" and "Invert vertical turn" (`--invert-horizontal-turn`,
  `--invert-vertical-turn`) reverse either direction. The flat test camera and
  the planet's heading turn follow the same rule. From the Sun (F2) a drag grabs
  the sky (it follows the pointer both ways) and the arrows look the way they
  point.
- **A low angle in space (task 74).** The space camera has one elevation for
  the system view (the star map starts from it, task 79). The first hand-over from the planet eases
  to `DEFAULT_ELEVATION`, 12 degrees above the plane (orbits as long ellipses,
  the star to the side); after that the elevation is the player's, kept for the
  match. It reaches 89 degrees above and below the plane; from below the
  picture keeps its up (the plane's normal points up the screen), so names and
  marks are never upside down, and picking and orders on the plane work from
  either side.
- **The focus stays on the plane (task 74).** In a system the focus always
  lies on the system plane: panning moves it within the plane (the ray from the
  pointer to the plane, from above or below), zoom to the pointer holds the
  plane point under the cursor (or anchors on the body under it), turning
  orbits about it. Near the horizon a pointer ray that meets the plane farther
  than four camera distances from the eye's foot, or misses it, stands for the
  point at that distance in its direction, so panning and zooming stop there
  instead of shooting off (the minimap's outline of the view is cut there too).
  Zooming into a system from the star map glides the focus onto that system's
  plane. Task 74's provisional star-map rule (the focus kept on a reference
  plane) is replaced by task 79's free focus below.
- **Every change of place is a flight** of short legs (out of the planet, up
  to a star-map height that fits the way, across, down), interrupted by any
  input. The camera never cuts.
- **Ships are findable at every level.** In orbit above the planet (task
  43), on the system plane, at the plane's rim toward the other end of their
  lane while between systems, and on the star map: a mark beside each system
  that has ships, an arrowhead on the lane for each ship in transit, its lane
  ahead lit and its destination ringed. A ship in transit stays selected;
  its departure and arrival are event lines, and clicking the event line
  flies the camera to it.
- **Discoverability.** Hovering a body, system or ship rings it and names it
  beside the pointer with what can be done; the pointer turns into a hand
  over what a double click enters; the help line explains the level; the
  first time a player's reach widens, the event line says how to see it.
  The minimap names the level, shows the ships, outlines the part of the
  plane in view and glides there on a click.
- The tier caps still bound everything: wheel, flights and focus requests
  (an interplanetary player cannot leave the home system's view).

### A star map you fly through (task 79)

The owner (2026-11-17): "In the galactic view there should be no plane. ... I
should be able to simply navigate a point cloud as you would while flying."
The solar plane stays exactly as task 74 made it, inside a system; outside a
system nothing refers to a plane.

- **Where it starts.** Zooming out of a system, the star map takes the system
  camera's exact pose. Past the distance at which zooming in enters a system
  (`ZoomCamera::flies_free`) the camera is free; the focus is a free point in
  space.
- **Turning** (middle drag, or as swapped in settings) orbits the camera about
  the focus about the camera's own axes: a horizontal drag about its up, a
  vertical drag about its right, so a drag does the same whatever the
  orientation. No elevation limit and no poles: it goes all the way over. It
  never rolls by itself; the orientation is kept orthonormal after every turn.
  The invert settings apply.
- **Panning** (Shift + middle drag) moves camera and focus together in the
  screen plane at the focus's depth; the point under the cursor stays under it.
- **The wheel** dollies along the pointer's ray, one gliding step per gesture:
  the picture scales about the point under the cursor at the focus's depth, or
  about the star under the cursor, so the focus closes on that star as the
  camera comes in. Zooming in close to a system enters it at the same distance
  as before.
- **Flying.** The arrows fly forward and back along the view and sideways,
  Shift + up and Shift + down fly up and down the screen, and the pointer at
  the screen's edge moves sideways and up and down; the speed is half the
  distance to the focus per second.
- **Level the view.** F4 turns the camera upright again (its up back to the
  map's north, the heading kept, the elevation within 89 degrees, no roll)
  over 0.8 s (`LEVEL_SECONDS`), for a player who got lost.
- **Entering a system** from any orientation, upside down included, eases the
  same way to a pose of that system's plane, while the focus glides onto the
  plane; the first frame does not move. Clicking or double-clicking a system,
  flying to a system or a ship and following one work as before.
- **The bound.** The focus stays inside the map's region: the sphere about the
  middle of the match's systems that holds them all, with 10 000 map units to
  spare (`ZoomCamera::map_region`, the one place for it; task 76 will widen it
  for the celestial home).
- **Only routes look like routes.** The routes (task 70's charted lines and
  uncharted stubs) are the only solid lines between systems. Constellation
  figures stay off by default (F3); shown, they are dashed, thin, in a warm
  sand that no route style uses, and drawn under the routes. The marks around
  systems and ships (colony rings, inhibitor rings, the hover ring, the charge
  ring, the ship diamond) face the camera, so seen edge-on they never become
  lines. F2 "Sky from the Sun" works as before.

Screenshots (universe seed 1, `--ai none`, `--view starmap`, scripts
`tasks/79-*-script.txt`): `img/star-map-79-before.png` and
`img/star-map-79-after.png` (the same pose and script with 0.0.73 and with this
task: the rings and drop lines gone, the colony ring facing the camera),
`img/star-map-79-above.png` and `img/star-map-79-below.png` (the map seen from
about 81 degrees above and 68 degrees below the old plane),
`img/star-map-79-flight.png` (a keyboard flight from Eta Hydrae past Minchir and
Rho Hydrae, six frames from separate runs ordered by progress) and
`img/star-map-79-figures.png` (seed 2: Aquila's dashed figure between Altair and
Alshain beside the blue route stubs, enlarged below; in seed 1 the only figure
line runs along a route and lies hidden under it).

### One camera, one scene (task 57)

Task 53's hand-overs swapped frames and cross-faded them; the owner saw a
jump. Now there is one perspective camera from the street to the star map
(`ZoomCamera::one_view`): the planet camera while it decides the picture,
then the space camera that continues it exactly. The planet frame, the
system frame and the star map only nest the coordinates; the same camera is
expressed in each and everything is drawn into one picture with one
projection. What changes with the distance is only what is drawn:

- **The loaded globe** is the same mesh at every distance, at its true place
  in its system; it is drawn as itself while it is more than 2.5 pixels in
  radius, then as the small textured sphere of the system view.
- **The sky from the surface.** The star and the other bodies stand in the
  sky at their true directions as small discs (the star 7 px with its glow,
  planets 3.5 px, rocks 2.5 px, each with a soft halo); they grow to their
  places as the camera leaves the planet. The directional light that
  represents the sun orbits the planet orb, and the star is where it comes
  from. Other systems are faint points of light in their true directions, as
  bright as the sky lets the stars be.
- **Space around the planet** (orbit rings, claims and colony rings, ships on
  the plane, names) fades in between the planet camera's range and the plane's
  own pose; each system's own detail (bodies, rings, ships) goes with how wide
  the system looks: all of it down to a quarter of the whole-system view, none
  at a twelfth, so the system shrinks onto the star map and then its star's
  glow swells into the map's halo. The same rule holds for every system, so
  changing the anchored system never changes the picture. The map's routes,
  names and ship marks fade in over three wheel steps past the whole system.
- **Ships** keep one look at every level. A ship with a composed model is
  drawn as that model in the system view too (task 69: the model of its
  owner's faction and age, near or far mesh by how large it looks, lit by the
  star from its direction, in the loaded planet's shadow when behind it, with
  a little light from above the plane out in space); a ship without one keeps
  task 53's hull. Above a planet hulls are drawn two to five times their true
  size by class (models at their own size); on a system's plane, since task
  96, at its true size there with a floor on screen and a class marker far out
  (below, "Ships in space that scale with the zoom"); in between, a ship in orbit of the loaded planet slides from its place
  above the ground to its place on the plane while its size blends in log
  space, starting from the size the globe drew. The sizes come from
  `et_view_scale`.
- **Wheel steps (task 74).** One notch of the wheel is one step: the window
  used to send three steps per notch (the toolkit reports three lines), so a
  notch left the low orbit, crossed the system or reached the star map. Notches
  within 80 ms of the one before (`WHEEL_GESTURE_MS`) belong to the same gesture
  and are dropped, so a misfiring or free-spinning wheel moves one step;
  fractional notches (touchpad, smooth scrolling) zoom continuously. Each step
  glides: the distance eases to its goal, 95 percent of the way in 0.2 s
  (`WHEEL_GLIDE_SECONDS`), and a step during the glide moves the goal on (or,
  turning back, starts from where the camera is); the point under the cursor is
  held frame by frame. The step is a factor of 1.2 near the ground, growing
  smoothly from one log unit below the planet camera's limit to a factor of 1.4
  by the planet's hand-over. On the test scale (a planet of 122 tiles) street →
  whole globe takes 21 notches (was 9: 28 steps of three per notch), street →
  whole system 32 (was 13), whole globe → whole system 12 (was 3 or 4) and
  whole system → whole star map 12 (was 3 or 4). The levels change at the same
  distances as before; the minimap names the level and the help line says
  where the camera is and how to turn and pan there.
- **Zoom to the cursor on the planet too:** the point of the ground under the
  cursor stays under it.
- **Ready for a 3D star map (task 59).** Star-map distances, the system
  nearest the focus and picking use all three coordinates; Shift + middle
  drag up or down tilts the camera about the focus, so a map with systems at
  different heights can be seen from any angle (since task 74 the plain middle
  drag turns, from 89 degrees above the plane to 89 below it; since task 79
without a limit on the star map). Task 59 fills the map with
  real stars in 3D (see "The real sky").

Screenshots: `img/camera-zoom-strip.png` (street to star map, four wheel
steps apart), `img/camera-handovers.png` (the old hand-overs, two steps
apart), `img/camera-sky.png` and `img/camera-sky-planet.png` (the star and a
planet in the evening sky), `img/camera-ship-planet.png` and
`img/camera-ship-system.png` (a transport above its spaceport, and on the
system plane). Task 74: `img/camera-system-12deg.png` (the home system at the
default 12 degrees, `tasks/74-system-script.txt`, `--view system`),
`img/camera-system-below.png` (the same from about 43 degrees below the plane,
`tasks/74-below-script.txt`), `img/camera-star-map-12deg.png` (the star map at
the default angle, `--view starmap`), `img/camera-wheel-steps.png` (six
consecutive notches out of orbit from `--view globe`) and
`img/camera-wheel-to-map.png` (0, 5, 10, 15, 20 and 24 notches: low orbit to the
star map).

## Rendering notes

- One camera for every level; each frame keeps its own coordinates near its
  origin (the planet frame centred on the planet, the system frame on its
  star, the star map) and the camera is carried into each by the similarity
  transforms that nest them, composed in doubles at draw time, so 32-bit
  floats stay precise from a building to the whole map. The layers are drawn
  far to near into one picture, each in its own depth range: the sky, the
  star map (no depth test), each system in view (the anchored one split
  around the loaded globe by distance, so bodies and ships in front of the
  planet are drawn after it), the globe.
- Level of detail: surface chunks near the camera → a coarse globe mesh →
  a shaded disc → a point of light.
- The star of the current system is the sun light; the shadow map follows
  the visible part of the surface.

### Ships in space that scale with the zoom (task 96)

The owner (2026-11-18): zooming did not change a ship's size against the planets, and zoomed
out ships stayed as large as planets. Presentation only; the simulation is unchanged.

- **True size near.** In a system a ship is drawn at its true size there: its model's own
  length (the longest of its extent across and deep, from the model's bounds at run time; three
  tiles for a ship without a model) times its `et_view_scale.planet_pct`, in the home planet's
  tiles (300 system units for a radius of 122 tiles, so 2.46 units a tile). A ship looks in
  space as it looks above its planet, so the hand-over from the globe has nothing to blend. With
  the seed's models: survey ship 15 units long, corvette 19, frigate 25, transport 23, carrier
  32, cruiser 38, battleship 72, orbital fighter 17 and bomber 22, against a moon of at least
  210 units across and the home planet's 600: a battleship a third of the smallest moon, four
  fighters long (test `ships_in_space_read_as_ships_beside_the_bodies` in `rom-app`).
- **A floor far.** A ship is never drawn shorter on screen than its floor: 14 pixels for the
  smallest class, times its class (its `system_pct` over the smallest `system_pct` of all the
  rows: survey ship and craft 14 pixels, corvette 17, frigate and freighter 20, transport and
  cruiser 22, carrier 25, battleship 28). The floor counts the length the ship shows the eye,
  never less than its model's width over its length, so a ship seen nose on is not drawn smaller
  than one seen side on. True size and floor meet in a smooth maximum in log space over a band
  of 1.5 either side, so nothing jumps.
- **A marker farther.** Once a ship's true size is under 15 % of its floor its class marker,
  in the owner's colour on a white rim, grows in while the model shrinks away, and below 7 % it
  is the marker alone: a chevron, or for a class 1.5 times the smallest or more (transport,
  cruiser, carrier, battleship) a long diamond, its nose along the ship's heading as the screen
  shows it, facing the eye. Seen from the focus distance (4 500 units) the smaller ships are at
  their floors as models; the whole system shows markers. Markers of one owner that overlap on
  screen are a group, and the group shows how many it holds ("×6"). Since task 105 models still
  held at their floor are counted the same way: a chain of overlapping ships of one owner is one
  group, its count above its right-hand edge so it covers no ship, and a pair that was in one
  group stays in it a little past overlap (1.4 times) so the count does not flicker
  (`img/105-floor-6-before-after.png`, `img/105-floor-20-before-after.png`).
- **Picking.** A ship's pick box is square, at least half its drawn length either way and never
  under 13 pixels (26 across), at every zoom; a dragged box takes a ship whose drawn length
  reaches into it. Clicks go through the existing pick events and selection. The floor is a
  length in render-target pixels; the pick box is reckoned from it in canvas pixels, stretched by
  the render scale, so at 50 % the box covers the hull as drawn (task 105,
  `img/105-pick-50.png`).
- **Ships holding a body** stand off at least 1.3 of its radii from its centre, so a ship at
  its true size beside a moon is not hidden inside it.
- **Above the globe**, ships aloft keep the same floor on screen (in length, by class); places
  and hover heights stay as task 72 set them. The globe hands its ships to the system before
  any of them would reach the marker, so it draws no markers.
- **On the star map** ships stay task 53's marks; ships of one owner flying one route within
  1 % of its length of each other are one mark, counted ("3 ships to Vega").

Screenshots (scripts `tasks/96-*-script.txt`): `img/96-close.png`, `img/96-mid.png`,
`img/96-far.png` and `img/96-system.png` (six ships, one of each class, beside a moon at four
zooms), `img/96-zoom-before-after.png` (the same four zooms with 0.0.93 and with this task),
`img/96-group-count.png` (the group of six counted at whole-system zoom), `img/96-far-click.png`
(a click on that marker selects the survey ship) and `img/96-orbit-fleet-before-after.png`
(task 72's twenty ships in orbit, ten wheel steps out).

### The celestial home and the ascended view (task 76)

Beyond the match region, in the real direction of the galactic centre (Sagittarius A*, right
ascension 17h45m40s, declination −29°00′28″) from the middle of the match's stars and 150 % of
their radius away, `rom-mapgen` adds the **celestial home** before play: a system with a black
hole at its centre (`black_hole`) and one mythical planet without a surface (`celestial`),
joined to nothing by routes and with no system space in the simulation. The star map frames
the match's systems without it; its region (`ZoomCamera::map_region`) widens to hold it. It
is drawn as a black sphere in a glowing accretion disc; the planet carries a residence for each
ascended player. Material players see it on the star map and cannot reach it; F6 flies the
camera there wherever the star map is open.

An **ascended** player sees the whole universe with no fog and no tier cap and moves freely
from planet to star map; it gives no orders to anything material, and descends with a city on
open land of any habitable planet. Everything else is in `docs/ascension.md`.

### Moons and asteroids brought to life (task 77)

Every resource body is given a **dormant surface** before play: a cube of 64 tiles a face
(`map_style.life_n`) of barren rock, whatever size the body is drawn, kept as a recipe and
neither shown nor simulated. An ascended player may **bring a resource body to life**: its
resource node is retired (claims on it end) and it becomes a small habitable planet with that
surface, drawn as a planet in the system view (a moon still circles its planet). Until a city
stands on it, the player that brought it to life **paints** it with brushes (land, water,
hills and mountains, grass, forest, desert, snow, deposits), each click a `paint` order applied
at a tick; heights are kept in the simulation for these planets, absolute about a fixed sea
level, so the renderer re-bakes only the chunks a stroke touched. Then it is an ordinary
habitable planet. Details in `docs/bringing-life.md`.

## Migration plan

Each step keeps the game working and every existing test passing.

1. **Topology in the simulation.** All geometry (neighbours, distance,
   stepping, circle and footprint iteration, unfolding) goes through one
   surface abstraction with two implementations: the current flat map, and
   the cube sphere. Existing scenarios keep the flat one.
2. **Sphere map generation.** One habitable planet as a cube surface from 3D
   noise, with starts, features and fairness; a flattened six-face image for review.
3. **Sphere rendering and the orbit camera.** Draw the planet as a sphere,
   place entities on it, orbit and zoom from the surface to the globe, and pick
   points on the sphere.
4. **Universe model.** Star systems, bodies and entity locations in the
   schema, generation and simulation: launch, land, move in system space,
   claim resource bodies by presence, travel between systems.
5. **Continuous zoom.** System and star-map views, frame switching, level of
   detail, and per-player camera limits by age.

Territory, fog of war, selection, victory and the computer opponent continue
in parallel on top of whichever topology is current.

## Defaults pending the owner's confirmation

| Question | Default |
| --- | --- |
| Travel between systems | fixed routes (lanes) between systems, with travel time by length — gives chokepoints to defend |
| Match size | one home system per race present, plus 2–4 neutral systems |
| Contents of a system | 1–3 habitable planets, 3–8 resource bodies |
| Planet sizes | home planets at the median; others vary within the range |
| Positive view range | camera stays on the home planet within the age's ground limit |

## Day and night (decided 2026-11-13)

The directional light that represents the sun orbits the planet orb by
default: one full orbit every `world.day_ticks` (5 game minutes by default
for now; the owner will tune it after playing), so every player gets day and
night in turn. Night is darker but stays playable. The sun direction is a
function of simulation time only, identical for every player; it is
presentation, with no gameplay effect for now. The planet's axis has no tilt by
default (`world.axial_tilt_mdeg = 0`), so there are no seasons yet.

The sky follows the light: blue by day, a short dusk and dawn, starry at
night; from orbit, space is black with stars, and every habitable planet
shows an atmosphere halo around its limb, brightest on the day side.

## Running a match (task 41)

`rom-app --sphere N` builds the same universe as `--universe`, with every
home planet's face size set to N (64–512). Other planet sizes keep the map
style's range, extended when needed to include N. `--age <ordinal>` starts
every non-neutral player in that age in universe, single-sphere and flat
matches; an explicit ordinal takes precedence over a script's `grant-age`.
`--single-planet --sphere N` preserves the isolated sphere (16–512) for
measurements and screenshots; `--single-planet` alone uses N = 192.
No arguments still selects the existing flat test/skirmish setup.

Resource terrain is discovered per player using `resource.first_age_id` and
the gather site's terrain requirements; the discovery gates placement and the
computer players only. Every terrain kind is drawn from the start of the match
(task 202), and the simulation never changes the generated terrain.
