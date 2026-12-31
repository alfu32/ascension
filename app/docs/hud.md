# In-match HUD: design specification

The owner supplied two mock-ups and three icon sheets as **look-and-feel
references**. They were generated as pictures, "right from afar, as an
ensemble": the layout and the chrome are approved; the pixels are not
production assets (text and numbers are baked in, icons are irregular and
partly off-theme).

| File (`app/docs/img/`) | Use |
| --- | --- |
| `01.HUD.png` | layout and chrome reference, single selection |
| `02.HUD.UNITS-SELECTED.png` | same, multiple selection |
| `03.…AssetSheet-1.png`, `04.…AssetSheet-2.png` | style of command icons (bottom rows); ignore the fantasy units and buildings |
| `03.…AssetSheet-2.png` | style of tiles, badges, status and resource icons; ignore fantasy subjects |

## How the HUD is produced

Nothing is cut out of the mock-ups. The HUD is **authored as vector artwork
and rasterised by the game** at the resolution it runs at:

- chrome panels, frames, buttons and bars: SVG sources in `app/assets/hud/`;
- command, resource, status and tab icons: SVG glyphs in `app/assets/hud/icons/`,
  drawn on a shared tile frame;
- unit and building tiles: **not drawn by hand** — later they are rendered
  from the game's own procedural meshes into thumbnails, so they always match the world;
- text and numbers: drawn live from a glyph atlas baked at start-up from a bundled libre font.

At start-up (or first use at a new size) the SVGs are rasterised with a pure
Rust rasteriser into one atlas texture plus a table of rectangles. The HUD is
then drawn by raylib as textured quads over the world view, in the same
offscreen frame. No UI framework is involved in the in-match HUD.

## Style (sampled from the mock-ups)

| Element | Value |
| --- | --- |
| Panel fill | near-black navy, `#0c1118` → `#141b24`, slight vertical gradient, ~92 % opaque |
| Inner panel / slot | `#0a0e14` with 1 px `#2a3340` line |
| Frame | gold bevel: light `#e8c98a`, mid `#b88a45`, dark `#6b4a1f`; 3–4 px with chamfered (cut) corners |
| Accent glow | cyan `#3fd0ff`, thin lines and soft glows under bars and on the active tab |
| Text | white `#f2f2f2`, labels in caps; positive rates green `#3ddc3d`; warnings amber `#f0b030` |
| Icons | gold glyph on dark tile; neutral, readable at 24 px |
| Title emblem | "ASCENSION" with "RISE OF MAN" beneath, laurel, top centre |

Game title: **Ascension**, subtitle **Rise of Man**.

The GPUI windows (launcher, lobby, server window) use the same palette, font and chrome through
`rom-app/src/style.rs` (task 112, `docs/launcher.md`).

## Layout

Design space **1672 × 941** (the mock-up size). Everything scales uniformly
by `min(width / 1672, height / 941)`; the top bar anchors to the top, the
bottom groups anchor to the bottom, left groups to the left, right groups to
the right, the minimap to the bottom centre. Rectangles are `x, y, w, h`.

### Top bar (y 0–130)

| Region | Rect | Content |
| --- | --- | --- |
| Caps block | 20, 5, 205, 122 | three rows: commerce `rate cap` (`320 / 500`), population `used / cap`, cities `have / limit`; a row flashes when at its limit |
| Resource block | 240, 8, 470, 110 | row 1 (y 16–58): food, timber, metal, wealth; row 2 (y 68–112): knowledge, oil, energy. Each cell: icon, LABEL, amount, `+rate` in green (amber and flashing when capped). Resources not yet available in the player's age are hidden |
| Title emblem | 700, 0, 270, 135 | static |
| Research block | 990, 10, 325, 110 | up to three rows: icon, tech name, progress bar (cyan), percent; empty rows hidden |
| Clock | 1352, 38, 62, 62 | game time `mm:ss` (or `h:mm:ss`) |
| Buttons | 1432, 42, 50, 50 · 1486 · 1540 · 1594 (same size) | diplomacy, chat, menu, pause; diplomacy opens or closes the diplomacy panel (task 196), menu opens the game menu (Esc too), pause holds or releases the simulation |
| Age | 1342, 13, 306, 24 | the person's age over the clock and the buttons, gold: `AGE 10 OF 15 · FUSION AGE` (task 160; the count from the rules) |

### Bottom left (x 0–612)

| Region | Rect | Content |
| --- | --- | --- |
| Message lines | 16, 578, 362, 56 | chat prompt line (a click, or Enter, gives it the keyboard) and the latest event line |
| Help line | 22, 644, 580, 34 | rollover help text |
| Palette tabs | 22, 692, 580, 38 | `<` BUILD · ORDER · TRAIN · RESEARCH `>`; active tab has the cyan frame |
| Command grid | 26, 742, 330, 176 | 5 columns × 3 rows of 58 × 52 slots, pitch 67 × 59, first slot at 28, 744 |
| Production queue | 370, 735, 232, 185 | title; three rows of icon slot (386, 772, 40 × 38; pitch 49) + progress bar; for the ascended painter the brush families (task 114) |

### Bottom centre

| Region | Rect | Content |
| --- | --- | --- |
| Minimap frame | 620, 620, 345, 321 | globe emblem on top |
| Minimap view | 690, 690, 240, 190 | the map; camera frustum outline; clicks move the camera |
| Minimap buttons | 636, 702, 38, 38; pitch 43 down | zoom in, zoom out, centre on selection, signal flag |
| Objectives | 705, 886, 200, 44 | button |

### Bottom right (x 975–1672)

| Region | Rect | Content |
| --- | --- | --- |
| Selection panel | 978, 672, 360, 258 | title line (`SELECTION`, a city's name, or `MULTIPLE SELECTION · n selected`) |
| Portrait | 995, 702, 125, 148 | tile of the selected type |
| Stat rows | 1138, 708, 180, 24 each; pitch 24; six rows | icon, LABEL, value: HP, attack, armour, range, garrison, workers — rows that do not apply are hidden |
| Sub-slots | 998, 860, 48 × 46; pitch 55; six | garrisoned units / abilities |
| Multi-selection grid | 1000, 716, 78 × 60 tiles; pitch 83 × 65; 4 × 3 | type tile, health bar under it, `×n` badge when stacked |
| Data tabs | 1350, 695, 132, 38; pitch 42; five | political, military, economy, diplomacy, wonders |
| Data view | 1485, 695, 160, 205 | content of the active data tab; the diplomacy tab lists every player and its standing: playing, ascending with its countdown, ascended, defeated (task 76) |
| Ascension banner | 586, 142, 500 × 24 a line, top group | every ascension under way and its countdown, in the player's colour (task 76) |
| Side panel | 16, above the chat line, 380 wide | the celestial home's residents and chat while the camera is in its system (task 76) |

Adjustments allowed by the owner: spacing and proportions may be tuned for
readability, as long as the arrangement and the chrome style are kept.

## Behaviour notes

- Every number comes from a HUD snapshot published by the simulation thread
  each tick (plain data: resources, rates, caps, population, cities, research
  in progress, game time, selection summary). The HUD never reads simulation state directly.
- Palette contents come from the rules (`production`, order vocabulary); the
  HUD does not hard-code any unit or building.
- Hit-testing: a pointer event inside a HUD region is consumed by the HUD and
  not passed to the world view.

## Implementation and preview (task 11)

`assets/hud/generate.py` is the authored source for all committed SVGs. Run
`python3 assets/hud/generate.py` from `app/` to regenerate, or append `--check`
to verify that the committed outputs match. The embed table in
`rom-render/src/hud_atlas.rs` lists every file; tests check both file coverage
and every required glyph name. The bundled DejaVu Sans Bold licence is in
`assets/fonts/LICENSE-DejaVu.txt`.

`HudPainter` builds a common list of artwork, text and progress quads. The
render thread draws that list with two uploaded atlas textures; the CPU
preview samples the same atlases and rectangles without calling raylib.
Both use the same minimap colours, aspect fit, entity dots and ground-plane
camera footprint. The terrain texture is baked once per terrain publication.
Atlas textures and glyphs are rebaked when scale differs by more than 10%.

```sh
cargo run -p rom-render --example hud_preview -- docs/img/hud-preview.png 1672 941
cargo run -p rom-render --example hud_preview -- /tmp/hud-preview-720.png 1280 720
```

The preview uses explicitly fictional sample counters and a small synthetic
map, with an empty selection and production queue. It is not a live-game
screenshot. Both preview and GPU sampling use bilinear filtering.

The application publishes HUD data for player 1 each tick. Income and the
commerce counter are **per configured income period**, as returned by
`World::income`, independent of real-time simulation speed. Commerce shows
the highest effective commerce-limited resource rate against its per-resource
cap; rates are not summed because the simulation caps each resource separately.
Resource artwork is presentation metadata selected by abbreviation, while
availability follows `first_age_id` and age ordinal. Stock and caps use the
simulation's APIs and the same player stats and constants.

Only active, front research orders appear; the captured `total_ticks` supplies
the progress denominator. The public simulation API exposes neither an event
stream nor pending orders before the next tick; messages remain empty until
an event feed exists, and submitted research appears after activation. No
simulation crate or database change is needed.

`--no-hud` hides the HUD and restores the full-frame projection centre.

The workspace version is drawn small in the bottom right corner (below the data panel, which
nothing else uses), right-aligned in the muted colour; it is the text of
`rom_render::hud::version_label()`. The window title reads `Ascension — Rise of Man <version>`;
the in-match menu and the launcher show it too, and `rise-of-man --version` prints it.

## Window chrome

The game window opens with the desktop's own title bar and borders (GPUI server-side
decorations: move, minimise, maximise, resize, close come from the window manager). The close
button goes through the same exit path as Quit. `--no-chrome` (launcher: Window tab, "No chrome")
opens a bare window. The title bar is outside the drawn area, so `--size`, `--screenshot` and
`--bench` give the same image size in both modes.
The automatic scale fits the design into the window but stops growing at 20 % above the scale a
1280 × 800 window gets: 0.92 of design pixels. The owner set the cap on 2026-11-23 and raised it
by 20 % on 2026-11-28 because the writing was hard to read. On a larger window the top and
bottom bars keep that height and the world gets the extra room.
`--hud-scale 25..200` overrides the automatic scale as a percentage of design
pixels (and follows the internal render scale). Oversized explicit scales can
crop panels. Diagnostic GPUI text is hidden unless `--stats` is supplied.
HUD surfaces consume pointer input; their controls are inert in this task.
The world projection centre and minimap footprint both use the centre of the
band between the top bar and bottom panels.

## Selection and orders (task 15)

The render thread picks (`rom-render/src/pick.rs`) and sends `PickEvent`s over a channel; the
simulation thread (`rom-app/src/selection.rs`) owns selection, control groups and placement
and publishes the selection panel, palette, queue and overlay data in `HudSnapshot`.
`View::terrain_point` is the single camera-ray to terrain function; replace it when planets
become spheres. Keyboard: palette slots are Q W E R T / A S D F G / Z X C V B; arrows pan the
camera, End resets it, Home frames the map, Ctrl+0..9 stores a group, 0..9 recalls it, A arms
attack-move when slot A is empty. Hidden `--script <file>` replays pick events (see
`rom-app/src/script.rs`); `docs/tasks/15-demo-script.txt` produced `docs/img/hud-selection.png`.

### The Order tab

Order buttons by slot (hotkey in brackets; a button shows only when a selected entity can use
it): Stop (Q), Attack-move (W), Orbit (E) and Travel (R) in a system's space, Release (R) for a
gather building, Unload or Launch craft (T), **Lift off** / **Climb to orbit** / **Take off**
(A: a landed ship, an orbital craft in the air, a landed aircraft; **Lift off** for a building
with its lift-off engines, task 170, whose Order tab opens only when chosen), **Land** (S: a ship or craft
in orbit comes straight down; aircraft arm a pick, then land on the open ground clicked or beside
the own airfield clicked, or where they are when Land is pressed again; task 123; a building in
the air arms its landing ghost, turned with R, task 170), Patrol (D) or Pause /
Resume governor, Trade route (F), the combat stances on the bottom row; a market shows Buy on
the middle row and Sell on the bottom row. Right-clicking an own airfield with aircraft
selected lands them beside it. With a building in the air selected (task 170), a right click on
the ground flies it there; from the Starfaring age (task 170b) a right click in the system view or
on the star map on a planet sends it to that planet's orbit, on a star to that star, on a point of a
plane to that point, and with another planet open, Land arms its landing ghost on that planet. Its
selection card says where it is bound ("Bound for the orbit of …: in the system's plane", "Landing
on …: coming down").

**Delete, attack ground (task 142).** **Attack ground** (G; a reticle over the ground, `icons/cmd_attack_ground`) shows for units
whose weapons throw a projectile; it arms a pick with a crosshair cursor, and the next click (or
right click) on the ground orders every such unit to fire at that point until stopped, walking
into reach first (a ship in orbit fires at the ground below with its surface weapons). Shift
queues the point and keeps the pick on. A selected unit's ground target is drawn as a red reticle
with a line from the unit. **Delete** (the Delete key, or the button with a bin, `icons/cmd_delete`, in the last slot, B; a
market's trades push it to T or G) removes the selected own units and buildings. A construction
site gives back its price × the work not done (the button names the amount); anything else
gives nothing back. A finished building asks first: the card shows **Delete? Yes** in the
button's place and **No, keep it** beside it, the help line names what goes, and a second Delete
also answers yes; Escape, No or another selection keeps it. A finished city cannot be deleted. A
building whose only order is Delete keeps opening on its own tab; its Order tab, once chosen,
stays open for that selection. Script: `key delete` presses the Delete key.

**Formations (task 143).** A selection with units that move has a second page on the Order tab,
**Formation** (the page arrows, or its slot keys once open): Square (Q), Compact (W), Circle (E),
Line (R), Double line (T), then Column, Wedge, Echelon left and right, Sparse, Envelop, Refused
and Mob (`icons/form_*`, dots with a chevron at the front). Alt+1 to Alt+9 pick the first nine
from any tab. The picked one is lit and stays for later selections until another is picked;
Square until then. Picking one forms the selection up at once: units standing or walking go
into it about the middle of where they are bound (an attack move stays one), ships holding a
body beside it take their places there again; units at work or fighting take it with their
next order. Every order a right click, attack-move, patrol, Orbit or Travel gives to two or
more movers names it, and the simulation lays the group out (`docs/database.md`, task 143).
Script: `key 4 alt`.

**Patrol routes (task 126).** Patrol, then click a point: the unit patrols between where it
stood and the point. Holding Shift while clicking keeps the pick on and adds a point; the click
without Shift gives the last one. The unit walks the closed loop start, point 1, point 2, ...,
back to the start, again and again, fighting on the way like an attack move. A selected
patrolling unit shows its route as thin lines in the player's colour with a small marker at each
point. A plain order replaces the route; a Shift-queued order behind a patrol is refused (the
patrol never ends, so it could never run).

## Controls

Middle-button drag turns the view at every level: on a globe it turns the
globe under the camera (the point under the cursor stays under it, along a
great circle), on a flat map it moves the ground the same way, and in a star
system or on the star map it orbits the camera about the focus.
Shift+middle-button drag does the other job: it turns the heading on a globe
or a flat map and pans in space. The setting "Middle drag: turn / pan"
(`--middle-drag pan`) swaps the two everywhere; "Invert horizontal turn" and
"Invert vertical turn" reverse the turning drags, which by default swing the
camera so the scene follows the pointer (`app/docs/world-model.md`, "Moving
between levels"). Right-button drag also pans on a flat map when nothing is
selected and no placement is active. The wheel zooms one gliding step per
notch (one per gesture: a burst of notches within 80 ms counts once), arrow
keys and the screen edges pan, End restores the starting view, Home
frames the map or globe, Backspace flies to the newest alert (task 118), and F10 flies to the
person's avatar on Empyrean and selects it (task 253). On the star map there is no plane (task 79): the
turning drag turns the camera freely about its own axes, the arrows fly
forward, back and sideways, Shift + up and Shift + down fly up and down the
screen, the screen edges move it sideways and up and down, and F4 turns the
camera upright again; the help line lists them. Existing selection, order and
palette hotkeys are unchanged.

**Direct control** (tasks 200 and 201, `app/docs/direct-control.md`): with one own unit selected
(a ground unit, an aircraft, or a spaceship in a system's space), **H** or the selection panel's
CONTROL (H) button puts the camera at the unit's eyes (a soldier), behind it (a vehicle, an
aircraft) or, for a spaceship, behind it in the system view. W A S D move a ground unit relative
to the view (W and S are the throttle of an aircraft and the thrust of a spaceship), the pointer
aims and turns the view near the screen's sides, Q and E turn, a left click fires at what the
reticle is on, Space uses its ability (a jump, a landing, holding station at a body), the wheel
sets the chase camera's distance. The palette with its tabs, the queue and the groups give way
to one panel (task 201: the artwork `chrome/direct_panel` is laid over the bottom-left frame, so
no empty frame shows beside it): "DIRECT CONTROL" and the unit's name in the title strip, then
health and reload side by side, what it does, and every key, one line each. A reticle stands in
for the pointer, red over an enemy; the help line names what it is on and says that a left click
fires at an enemy. H or Escape hands the unit back; the camera returns to where it was. The game
menu's key line names H.

## Palette states and research

Ready commands use their normal gold artwork. Unaffordable commands are
darkened; locked commands use a cached greyscale atlas. Hover shows the
name, current ramped price and missing resources or first unmet prerequisite
OR-group. Completed nonrepeatable research uses a gold check badge; queued
research has a cyan progress bar and cannot be submitted twice.

A producer's RESEARCH palette shows the lowest unresearched level of each
track, the next age, and its other unresearched technologies. Completed
technologies remain visible in the RESEARCH data tab: four track rows of
13 squares and age pips (gold = done, cyan = queued or active, white outline =
next, grey = later). Obsolete unit steps and locked successors are hidden;
a line with no unlocked step previews its first step in greyscale.
Building pages retain locked buildings and use the authored grid order.

Selecting a city shows all own completed cities' economic radii as thin
white dashed circles and as circles on the minimap. Placement also shows
economic radii when the building requires them; city placement shows red
spacing circles around every existing city. The placement footprint has a
thick green/red contour and an owner-colour translucent ghost at the future
building's height. Fresh construction sites retain a dashed contour and the
ghost until their first construction work.

Walls and minefields are dragged (task 147b). With a wall, palisade or defensive line armed,
the left button pressed on the ground starts a line and the drag draws it along the ground:
each site shows its footprint and an upright pane along the line, green where it can stand and
red where not, and the help line gives the count and the price of the whole line. G, or a right
click while the button is held, drops a gate (three tiles along the line) at the pointer; the
release builds the line, the selected builders taking it in order, one stretch each. A press on
an own wall continues the line from it. The tool stays armed for the next line until Escape or
a right click. A minefield type drags a rectangle of mines. Every segment and gate faces along
its line, diagonals included: its model turns with it and a diagonal one is stretched to meet
its neighbours.

Turning and gates (task 165). While any other building is armed, R turns its ghost 45°
clockwise and Shift+R back; Ctrl with the mouse wheel does the same (the plain wheel still
zooms). The ghost, its check and the construct order follow the turn, which stays for the next
placement of that type until the tool is disarmed. A gate is dragged like a wall: the drag lays
gates side by side, each turned along it (a short flick lays one, turned towards it; a click
lays one with the ghost's turn). Pointed at an own segment or field of its line (the segment
type's `et_fortification.gate_type_id`), a gate snaps onto that tile along the wall; it fits
over a straight run of own segments as wide as the gate, which give way to its site at once and
without refund, and gates of a drag that fall on such a wall go into it the same way. While a
tool is armed, the help line keeps a short hint on its first line ("Drag to build the wall ·
Esc stops", "Press G to drop a gate · release to build", "Drag to lay gates · R turns · click a
wall to put one in", "R turns it"), with the line's count and price, or why the ghost is red,
beneath it.

Turned at true size (task 177). Only a line piece (a building with an `et_fortification` or
`et_field_emitter` row: segments, gates, field emitters) is stretched by √2 on a diagonal; every
other building turned 45° is drawn at its true size, centred on its footprint, and its ghost
the same. Its footprint is the square its turned corners reach (task 179, `turned_footprint`):
side ceil((w + h) / √2), so a turned 4 × 4 barracks reserves 6 × 6 and its ghost shows that
square round the barracks drawn at 4 × 4; a line piece keeps the square of its longer side.

Lift off and Land (issue #181, task 177). The Order tab's Lift off (also Take off and Climb to
orbit) shows `icons/cmd_lift_off`, a craft rising off the ground on its plumes between two
upward arrows; Land shows `icons/cmd_land`, the craft coming down onto a pad between two
downward arrows. They serve buildings with lift-off engines, ships and aircraft alike
(`docs/img/177-lift-land-icons.png`).

The CPU HUD preview includes all five button states and a sample research
overview. It uses the same artwork and quad composition as the GPU HUD:
`cargo run -p rom-render --example hud_preview -- docs/img/hud-states-preview.png 1672 941`.
This is synthetic interface data, not a match screenshot.

Script support adds `researchers` (select completed track-research producers)
and `hud data 4` (open the research overview). Setup resource `grant` lines
also apply to flat and single-sphere matches. The task 30 scripts use real
construction and research orders, then slow the simulation for capture.

## Palette icons (task 91)

Every build, train and research button has a picture of its own, chosen from data
(`rom-app/src/palette_icons.rs`), never from definition keys:

| Button | Picture |
| --- | --- |
| Building or unit | its own model in the player's current look (`ModelBook::resolve`; a type with no look yet in the player's age shows its earliest look) |
| Technology with `upgrade_type` | the new type's model with a green upward chevron (`chrome/mark_upgrade`) |
| Age advance (`set_age`) | the emblem of the age it reaches, `icons/age_<ordinal>` (14: hand axe, column, castle gate, cannon, quill, factory, aeroplane, microchip, robot arm, fusion ring, rocket, ringed planet, infinity, spiral galaxy) |
| Track level (`tech.kind = 'track'`) | `icons/track_<tech.track>` (military, civic, commerce, science) with the level as gold pips in rows of five in the bottom-left corner |
| `ascend` | `icons/tech_ascension` |
| `change_faction`, `reveal_map`, `enable_rule`, `grant_ability` | `tech_unify`, `tech_reveal`, `tech_rule`, `tech_ability` |
| `unlock`, `spawn` of a type | that type's model |
| Modifiers only | what the first modifier improves, with the chevron: a resource's icon for `income.<resource>`, the model of its target type or of the first type of a narrow tag (at most four types), else the stat's icon |
| Anything else | one icon per kind: `tech_upgrade`, `tech_project`, `tech_government`, `tech_evolution` |

The production queue uses the same pictures, and so do the selection panel's tiles and the
workers inside a building (task 145, below). Hover and help are unchanged.

Model pictures are rendered on the render thread (`scene/icons.rs`): the models a snapshot's
palette and queue name are drawn side by side into one strip through an orthographic camera at a
fixed three-quarter view (35° off the front toward the model's right, 30° above the ground), idle
at the start of their cycle, in the review gallery's mid-morning light and player one's colour,
on a transparent ground, four times larger than the icon. Each fills its cell by its width and
by its height without the top and bottom 5 % of its vertices, so a spear or a mast does not
shrink a figure to a speck. The strip is read back without waiting (a pixel pack buffer behind a
fence, taken a frame or two later); each picture is filtered down and outlined in the vector
icons' dark outline colour (`hud_icons.rs`), then written into a shelf of 160 slots below the
artwork in the HUD atlas and its greyscale copy (`hud_atlas.rs`), so locked buttons grey them
like any icon. At most 15 pictures (a page) are drawn at a time; until a picture is ready the
button shows its generic pictogram. A picture is keyed by model index, so an age that changes a
type's look renders the new one; when the shelf is full the slot of a model no longer shown is
reused. Each batch prints one line to standard error: count, edge, drawing and finishing time,
and the atlas size.

Measured on this machine (Intel HD 530, 1280 × 800, automatic HUD scale 0.77): icons 34 px
drawn at 136; the shelf adds 3 rows (108 px) to the atlas, 2048 × 467 → 2048 × 575. The first batch of a
session costs about 16 ms of drawing on the render thread (the driver's first use of the strip),
later ones 0.1–4 ms, plus 0.5–4 ms to finish 1–15 pictures; pictures are ready about 20–30 ms
after they are drawn.

## Selection portraits (task 145)

The selection panel shows the selected types' own models instead of generic pictograms; counts,
health bars and clicks on a cell (select only that type) are unchanged.

- **Picture of a type.** The app resolves each selected type's composed model as the world view
  draws it: the owner's faction and age through `ModelBook::resolve_any`
  (`HudTile::model`, `HudCard::model` and `HudCard::owner`). A type without a model keeps its
  generic pictogram.
- **Tiles.** A multi-selection cell and a worker inside a building use the palette's model
  pictures (the 160-slot shelf above, player one's colour): 44 design pixels in the cell's
  top left, the `xn` count at the top right and the health bar beneath as before. The models the
  tiles show count as shown, so their slots are not reused while on screen.
- **Single selection.** The large tile shows a portrait: the same three-quarter view, light and
  outline, rendered at 84 design pixels (four times larger, then filtered down) in the owner's
  colour, so a foreign unit wears its own colour. Portraits are keyed by model and owner and
  kept in their own shelf of 6 slots below the model pictures in the HUD atlas; when it is full
  the oldest portrait not shown is replaced, so selecting back and forth draws nothing again.
  Until the portrait is ready (a frame or two after the first selection) the tile shows the
  model's smaller picture when it has one, else the pictogram.
- **When.** On first use: a portrait goes before a batch of palette pictures, one batch at a time
  on the render thread. Nothing is drawn while every shown picture is in the atlas.
- **GPU memory (task 121).** Two render targets are kept and reused: the palette strip, always
  15 cells wide whatever the batch (only the cells drawn are read back), and one square portrait
  target; each is made again only when the HUD scale changes. Pictures go into the existing atlas
  textures with `UpdateTexture`; no texture is made per picture or per frame.

## The ascended palette (task 114)

An ascended player commands nothing material. Its ORDER tab holds Descend and Bring life; its
BUILD tab holds the painting brushes (`docs/bringing-life.md`) when the camera is on the globe of
a planet it brought to life and no city stands there.

- **Families in sight.** The production queue panel (370, 735, 232, 185), empty for an ascended
  player, becomes **BRUSH FAMILIES**: five rows (380, 768 + 30 n, 218 × 27), one per
  `life_brush.family` (Land, Water, Elevation, Biomes, Deposits) with the family's icon
  (`brush_land`, `brush_water`, `brush_elevation`, `brush_biome`, `brush_deposit`), its name and
  its number of brushes. The family shown in the grid has the cyan frame and a lighter fill; a
  cyan square before the count marks the family of the brush in hand. A click on a row shows
  that family's brushes in the slots, in `def.sort` order; the page arrows still step through the families, and the
  slot keys (Q W E R T / A S D F G / Z X C V) pick brushes. The page name over the grid is not
  drawn while families are listed. Rollover on a row names the family and its brushes.
  `HudPalette::groups`, `HudRegionKind::PaletteGroup`; script `hud family <n>`.
- **Brushes told apart.** Each brush button shows a picture (the icon of the resource a deposit
  yields: its node's, or that of the gather site that needs its terrain beside it or stands on
  it, as the oil well on oil; else its family's icon), a swatch of the terrain it lays along the bottom of the tile (the
  terrain material's `base_colour`, else its `colour`; none for a brush that keeps the
  terrain, such as hills) and its size as one to three rising bars at the right: its rank by
  radius among the brushes of the same family, terrain, node and height (small, wide, huge).
  `IconMark::Brush`. Rollover: "Desert, wide · wide brush, 18 tiles across".
- **Generate at random (task 258).** The last slot of every brush page (B) holds **Generate at
  random** (`icons/life`): one click replaces the planet's geography and resources with a new
  random world from the match's planet generator (`docs/bringing-life.md`, "Generating at
  random"). Rollover: "Replace this planet's geography and resources with a new random world. Use
  it as often as you like."; its price line counts the worlds made ("World 3"). No confirmation;
  the event line says "Tarf II moon regenerated (world 7)". A family of more than fourteen
  brushes takes a second page. Locked, with the reason, where the player may not paint or the
  match has no planet generator. Script: `hud slot 14` on the Build tab.
- **Brush strokes (task 150).** With a brush in hand the left button press, drag and release on
  the ground paints along the path (`HudSnapshot::painting`; the picker sends `PickEvent::Stroke`
  and `StrokeEnd` and draws no selection box). The other buttons, the wheel, the keys, edge
  scrolling and the minimap keep their camera jobs. See `docs/bringing-life.md` "Painting".
- **Says what to do.** With the BUILD tab open the hint line names the families ("Paint land,
  water, mountains, biomes and deposits", then "Pick a family on the right, then a brush (Q to
  V), and click the ground"), or the brush in hand and how to put it down. A hint holding a
  line break is drawn as the help line's two lines. On a planet the player may not paint, the BUILD tab is
  closed; its rollover (`HudPalette::tab_notes`) and a click on it say why ("You did not bring
  Earth to life: only a planet you brought to life is painted", or that a city stands there,
  or, at the system and star-map levels, to paint on a globe).

## The age, live rankings and what a button improves (task 160)

Owner, 2026-11-25: "the age the player is into clearly marked on the hud or on the mini stat
rankings", "realtime mini stat rankings of all the players in the game on the hud", and the hover
indication "to also show what it improves".

- **The age.** The top bar names the person's age in gold over the clock and the four buttons
  (design 1342, 13, 306 × 24, the empty band of that block above them): "AGE 10 OF 15 · FUSION
  AGE", counted from one as the new-age dialog counts, the age's name from the rules
  (`HudSnapshot::age`, `rom-app/src/ranking_view.rs`). The snapshot is rebuilt every tick, so it
  changes the tick an advance completes.
- **Rankings.** A panel at the right edge of the world, 12 design pixels under the top bar and
  320 wide (`HudSnapshot::rankings`, `HudPainter::rankings`): a row per player, best score
  first, ties by id, each with its colour, name ("You" for the person, as the diplomacy tab
  names players), its age's short name (`assets/text/ages.toml`), its score with thousands
  separators and three thin bars, military (red), economy (green) and research (cyan). The
  numbers are the match report's: `World::score` and its parts `World::score_parts` (task 160,
  read-only): military = units trained, kills and cities captured; economy = resources gathered,
  buildings and cities founded; research = technologies and the highest age. Each bar is the
  player's part as a share of the best player's. The person's row is lit gold; a defeated
  player's row is grey and reads "Defeated"; an ascended one reads "Ascended" in cyan. A legend
  of the bars and "F8 HIDES" close the panel. Only what the match report shows is shown: ages
  and scores are public, nothing else about another player.
  - It is worked out once per game second (`RankingBoard`, kept by the simulation thread) and
    published with every HUD snapshot; drawing it formats nothing, and HUD text that fits its
    field is drawn without a copy (the painter reuses one glyph buffer).
  - It never reaches the bottom panels: rows that would go below the top of the bottom right
    chrome are left out (only on very small windows). It is not a HUD surface: the pointer
    passes through it to the world.
  - **F8** shows or hides it (shown by default; free in the game, the menu, the chat and the
    camera keys: F2–F7 and F9 are taken). The game menu's key line says so ("F8 rankings") and
    the panel's legend ends with "F8 HIDES". Script: `rankings` toggles it.
- **What a button improves.** Hovering a build, train or research button opens a panel over the
  help line (its bottom on the line's top, as wide as its longest line) listing what the
  definition does, from data (`rom-app/src/effects.rs`, one function from a definition id to
  lines, `HudButton::effects`):
  - an age advance: "Advances to Fusion Age";
  - an upgrade: "Upgrades Spearmen → Hoplites";
  - a building or unit: its main stats as the player would have them now ("Hit points 120 ·
    armour 1", "Attack 6 · range 5 tiles" or "· melee", "Holds 10", "Gathers Food",
    "Population 1");
  - each modifier row: "+10 % gathering: Food", "+25 % hit points: City, Automated Colony",
    "+1 armour: Stone Wall", "+2 tiles border: Temple", "-4 % research time", "Gains mine
    detection: infantry"; rows that differ only by target share a line. The target is the type
    named by the row or the types its tag marks for the player when they are one or two, else
    the tag in words; a resource stat names its resource. Amounts read in their units: tiles for
    distances, seconds for ticks, percent for `pct` and `mul` rows;
  - other effects: "Enables market trading", "Grants …", "Reveals the map", "Becomes Humanity",
    "Ascends: leaves the material plane";
  - "Unlocks Theology", "Unlocks Smelter, Fort, Pikemen +21 more": what it (or the age it
    reaches) is a prerequisite of for the player, types first, three named.
  - a single upgrade also says what the new type improves: "Hit points 100 → 115 · armour 2",
    "Attack 9 → 10 · melee"; a type that keeps its name reads "Improves Levies".
  With more than seven lines the first six are shown and "+N more" in grey. The words for each
  stat are a presentation table by stat key (like the resource artwork); a stat not in it reads
  as its key in words.

Screenshots (`rise-of-man --universe --seed 1 --sun fixed --size 1280x800`, the exact lines in each
script): `img/160-rankings.png` (`tasks/160-rankings-script.txt`, four players),
`img/160-research-hint.png` (`tasks/160-research-hint-script.txt`) and `img/160-upgrade-hint.png`
(`tasks/160-upgrade-hint-script.txt`).

## Game menu (task 63)

The menu button and Esc open a GPUI overlay on the world view (resume, save game, load
game, quit); the simulation is held while it is open. Save asks for a name (default: map,
age, date). F5 quick saves, F9 loads the newest quick save. The pause button holds the
simulation; the event line says Paused or Resumed. The overlay is not part of the raylib
frame, so `--screenshot` does not show it (use `import -window root`, see `docs/launcher.md`).

## Chat (task 94)

Enter or a click on the chat line gives the chat the keyboard: game hotkeys and camera keys
wait. Type; Left, Right, Home, End, Delete, Backspace and Ctrl+V edit; Enter sends, Escape drops
the line; Tab or Shift+Enter picks the channel (All, Allies, and Celestial once ascended), shown
as a coloured tag and remembered for the match. The latest lines show over the world at the left
(sender in the player colour, channel tag) and fade; F7 or the chat button opens the history,
Up/Down/PageUp/PageDown scroll it, Escape closes it. Lines are presentation, never orders: they
leave through one `ChatSink` (`rom-app/src/chat.rs`) with their recipients, so network play can
relay them. A save keeps the log in its settings under `chat.log` (a save without it loads with
an empty log). Scripts: `key enter|escape|tab|left|...`, `type words`, `chat [channel] words`,
`chatfrom <player> <channel> words`, `hud chat 0`, `hud top 1`.

## Alerts (task 118)

Owner, issue #3: "when one of your cities gets attacked … you will be notified that you are
under attack. And it will say which city is under attack. And maybe even put a signal on a marker
on the mini-map." The simulation raises the alerts (`World::alerts`, `rom-sim/src/alerts.rs`); the
interface words and marks them (`rom-app/src/alert_view.rs`).

- **Under attack, from the first age.** When an enemy's blow damages a building or unit of the
  player, the event line says where, in the notice look of every other event line (an alert
  stays up as long as its marker, 10 s, where other lines stay 5 s):
  "Your capital is under attack", "Your city 3 is under attack" (cities are counted in the order
  they were founded; cities have no names yet), "Your army is under attack near your city 2"
  for units outside the player's territory, "… on Mars" off the home world, "Your ships are under
  attack in the Sol system" in space. The place is the city whose ground holds the victim (a
  building of the city, or anything inside the player's borders: the nearest city), or for a unit
  in the field the nearest city of the player on that body. One alert per city (or the field
  near it, or a body without a city) per `alert.attack_repeat_ticks` (600 ticks, 30 s), counted
  from the alert: a battle is one line. Allies are not alerted about each other; the attacker
  hears nothing. A soft two-tone chime and the announcer ("Under attack") sound it, at most every
  12 s (task 125); an arrival chimes too.
- **Foreign ships jumping in.** A jump detector (`docs/world-model.md`, "Jump detectors") says
  "Foreign ships entered the Sol system: 3 ships of Romans (2)".
- **Markers.** For `alert.marker_ticks` (200 ticks, 10 s) a ring pulses once a second at the
  place, red for an attack and amber for an arrival, and fades over its last quarter: on the
  planet's minimap (`HudSnapshot::alerts`), in the system view and its minimap at the planet or
  the arrival point, and on the star map and its minimap round the system (`SpaceSnapshot::alerts`)
  — so an attack on another planet shows on the star map.
- **Going there.** A click on the event line flies the camera to what the line is about (the
  victim while it lives, else the city; an arriving ship); **Backspace** flies to what the newest
  alert is about while its marker lasts (`HudSnapshot::alert_about`, `Key::LatestAlert`). Space
  stays the selection key.

Alerts are presentation: not hashed and not saved (a loaded game starts with none). Computer
players ignore them; they see the state.

Screenshots (self-ending scripted runs): `img/118-under-attack.png` (`tasks/118-attack-script.txt`:
the event line and the red ring on the minimap) and `img/118-jump-detected.png`
(`tasks/118-jump-script.txt`: the event line, the revealed ships and the amber ring on the star
map).

## Capital markers (task 131)

Every capital the player knows is marked, at the level it is known (`World::known_capitals`,
task 130) and nothing finer. The own capital (and an ally's) is always known in full, from the
first tick.

| Known by | Star map | System view | World view and minimap |
| --- | --- | --- | --- |
| its system | the emblem left of the star | — | — |
| its planet | the emblem left of the star | the emblem above the planet and a thin ring round it | — |
| its city | the emblem left of the star | the emblem above the planet and a thin ring round it | the emblem over the city, a band round it, the emblem on the minimap |

- **The emblem** is one vector icon, `icons/capital` (a crowned star), authored white and grey
  with a heavy dark outline in `assets/hud/generate.py` and tinted with the owner's colour when
  drawn, so the outline stays dark on any ground. It is drawn on the 2D batch after the world,
  with the health bars, so terrain and buildings never hide it; over a city it stands above the
  city's model (above a remembered city's last known place when the city is not drawn), keeps
  one size on screen from the closest camera to the whole-planet view and is hidden only past
  the planet's horizon. Several capitals on one planet or in one system stand side by side.
- **The band** round a capital city lies on the ground in the owner's colour, 1.5 tiles outside
  the city's economic radius (the circle a selected city shows).
- **Remembered** capitals (known at city level, not in sight now) use the same emblem and band,
  faded and greyed, at the place last known.
- On the star map the emblems stand left of the star, clear of its colony rings; the system's
  name and its ship marks stay on the right, and labels give way to emblems (the pointer's
  tooltip excepted).
- **The selection panel** titles a selected capital "<name> — Capital" in gold ("Capital" under
  the title when the name leaves no room), and the help line says what losing it means under
  the capital elimination rules ("Your capital: if an enemy holds it long enough, you lose the
  game"; sudden death: "if an enemy takes it"). Under conquest elimination, the default since
  task 221, it says that the capital passes on: "Your capital: if lost, your largest city takes
  over; income, research slow 5 min" (an enemy's: "taking it slows
  its owner's income and research for 5 min").

The views read it from the world the simulation thread already holds: `HudSnapshot::capitals`
(city level, on the shown planet) and `SpaceSnapshot::capitals` (every known capital's system
and, from the planet level, its planet), built in `rom-app/src/capital_view.rs`.

Screenshots (self-ending scripted runs, `rise-of-man --universe --players 2 --ai none --seed 1
--sun fixed --size 1280x800`): `img/131-capital-world.png`, `img/131-capital-globe.png` and
`img/131-capital-system.png` (`tasks/131-own-capital-script.txt`, the own capital at the normal
camera height, from the globe and in the home system), `img/131-capital-starmap.png`
(`tasks/131-known-capitals-script.txt`: Total Network, the home system and player two's marked),
`img/131-capital-remembered.png` and `img/131-capital-minimap.png`
(`tasks/131-remembered-capital-script.txt`, `--start-placement together`: player two's capital
known but out of sight, faded on the ground and on the minimap).

## City names (task 144)

Every city has a name (`World::city_name`; the lists and the rules are in `database.md`, "City
names"). The views show it in four places:

- **Over the city.** The name stands over every own and allied city on the shown surface, and
  over another player's city while its ground is in sight, in the owner's colour (lightened as
  the emblem is) with a dark shadow. It hangs where a capital's emblem would, centred over the
  city; a capital's name stands to the right of its emblem, level with it. Names are labels of
  the 2D batch (`HudGpu::draw_city_names`): they give way to the emblems and to the pointer's
  tooltip, and two names that would cover each other keep only one. `HudSnapshot::city_names`,
  built in `rom-app/src/city_view.rs`.
- **Stellarators (task 255).** A stellarator's name and address ("Asellus Australis I · 7T9")
  ride in the same list and style, in the neutral colour, for every player where the gate is in
  sight (`rom-app/src/stellarator_view.rs`, `shown_labels`).
- **On the minimap's tooltip.** With the pointer on a city's dot on the surface minimap (within
  nine pixels), the help line reads the city's name and whose it is ("Your capital", "City of
  Ashscale Brood (2)").
- **On the selection panel.** A selected city's name heads the panel instead of `SELECTION`
  (gold for a capital). For an own city the heading is the **rename field**: a click on it
  (`HudRegionKind::CityName`; a script's `hud name 0`) opens it on a dark ground, holding the
  name with the caret at its end; it takes every key while open (characters, paste,
  Backspace, Delete, arrows, Home, End). Enter gives the `rename_city` order with the name typed
  (a blank name renames nothing), Escape closes it, and so does a change of selection. The
  help line says "Enter keeps the name, Escape cancels". The command card is untouched: the
  Order tab's pages and Alt+1..9 stay the formations'.
- **In alerts and the match report.** "Your capital Roma is under attack", "Ostia is under
  attack", "Your army is under attack near Ostia"; route lines ("Next: land beside Ostia"). The
  match report lists each player's cities by name, the capital first and marked.

Screenshots (self-ending scripted runs, `rise-of-man --universe --players 2 --ai none --seed 1
--sun fixed --size 1280x800`): `img/144-city-name.png` (`tasks/144-city-name-script.txt`),
`img/144-rename-field.png` (`tasks/144-rename-script.txt`), `img/144-renamed.png`
(`tasks/144-renamed-script.txt`), `img/144-alert.png` (`tasks/144-alert-script.txt`) and
`img/144-minimap.png` (`tasks/144-minimap-script.txt`).

## The pointer: side, order badge, target flash (task 151)

What the pointer rests on in the world answers two questions at a glance: is it on something,
and whose is it.

- **One pick a frame.** The render thread picks the entity under the pointer once a frame
  (`PickController::pointed`, `PickContext::entity_at`, allocation-free; in space the ship
  under it, `space::nearest_ship`) and tells the simulation thread with
  `PickEvent::Pointed` whenever the answer changes, even when the pointer stands still and the
  entity moves. Only what is drawn can be picked, so the fog hides what it hides.
- **A pick that forgives a little.** A pointer on no pick box still takes the entity whose
  drawn box is nearest on screen within `PICK_SLACK` = 8 design pixels (scaled with the HUD:
  6 pixels at 1280 × 800, 8 at 1672 × 941); a box under the pointer always wins, nearest to the
  camera first; ties go by id. In space the slack is added to each ship's pick box, which
  already follows its drawn size (tasks 96 and 105). Clicks, right clicks and the hover use the
  same pick.
- **Outline by side.** `HudSnapshot::pointer` (`HudPointer`, filled by
  `rom-app/src/selection/pointer.rs`) names the entity, its `Side` and the line of help. The
  world draws a ring a little outside the selection ring and one line thicker (corner
  brackets round a building), in the side's colour lightened by a third, whatever the team
  colours: own green, ally cyan, enemy red, neutral grey.
- **Selection rings by side.** Selection rings and outlines take the same side colours
  (`HudSnapshot::sides`, each player's side indexed by id), not the team colour: an own
  selection is green, an inspected enemy red, nature grey, on the surface, in orbit, in system
  space and on the star map. Health bars, borders, the minimap and city names keep the team
  colour, which tells players apart. On the surface and in orbit it is overlay geometry (`overlay::pointer_marks`); in system
  space a ring outside the ship's marker, on the star map round its mark.
- **The order badge.** While the selection can act on the entity, a 30-pixel tile above and right
  of the pointer (clear of the arrow and of the space tooltip), framed in the side's colour, shows the order a right click gives: attack, build (an
  own site), repair (a damaged own building), gather (an own gather site), carry (a relic),
  board (a carrier), trade (a city), land (an airfield), rally (a gather site for a producer).
  The badge and the right click share one decision (`Controller::right_order`), so the badge
  never promises an order the click does not give. Open ground: no badge. The window's cursor
  is a crosshair while the badge is an attack (`RenderBridge::pointer_attack`).
- **The help line** reads "Enemy · Corvette (Ashscale Brood) · 80/100", "Yours · Spearman ·
  100/100", "Enemy · City (…) · Ostia · 900/900"; its second line is what a right click does
  ("Right-click: attack", or a carry's or trade route's own line), else the simulation's own
  help. In space the tooltip under the pointer names a ship the same way, in its side's colour.
- **Target flash.** When a right click gives an order on an entity, its ring flashes twice
  (`HudFlash`, 12 ticks: lit, dark, lit, dark) in the order's colour, red for an attack, green
  for a friendly order; ground orders keep the move marker. Ships in space flash as units do.
- Nothing above reaches the journal: presentation only.

Screenshots (`rise-of-man --universe --players 2 --ai none --seed 1 --sun fixed --size 1280x800`,
the exact lines in each script): `img/151-enemy.png` (`tasks/151-enemy-script.txt`),
`img/151-own.png` (`tasks/151-own-script.txt`), `img/151-miss.png` (`tasks/151-miss-script.txt`),
`img/151-system.png` (`tasks/151-system-script.txt`) and `img/151-orbit.png`
(`tasks/151-orbit-script.txt`). A script's `point <entity> [dx,dy]` puts the pointer on an
entity as it is drawn.

## Sound (task 125)

What plays when is in `docs/sound.md`. In the HUD: a click on any HUD button (a quiet click), the
selection's leader says its acknowledgment, an order is answered by the first ordered unit's line
(at most one line every 0.6 s), a refused order or placement plays the error cue.

**Settings.** The launcher's Advanced screen has a **Sound** group, saved with the other settings
in `launcher.json`; every game the launcher starts (Play, Host, Join, Continue, a saved game) is
given them, and its own controls click at that volume:

| Control | Option | Default |
| --- | --- | --- |
| Master volume | `--volume <0–100>` | 100 |
| Music (task 133) | `--music-volume <0–100>` | 100 |
| Units: voices, shots, blows, movement | `--units-volume <0–100>` | 100 |
| Buildings: lines, work, construction, training and research cues | `--buildings-volume <0–100>` | 100 |
| Environment: the ambience beds | `--environment-volume <0–100>` | 100 |
| Announcements: alerts, announcer, interface | `--announcements-volume <0–100>` | 100 |
| Mute while the window is not focused | `--mute-unfocused <on|off>` | on |
| No sound at all (benchmarks, CI) | `--mute` | off |

Task 133 made the volumes the mixer's categories (`docs/sound.md`, "The mixer's categories"):
each a slider 0–100 % in the launcher's Sound group, applied at once. Each scales the engine's
gentle default mix (master 0.8; voices 1.0, effects 0.8, ambience 0.6, music 0.5 under it), so
100 is that mix. The old options and saved values (effects, voice, ambience) are read as the
categories they stand for. The group ends with the **Launcher music** switch (also on the home
screen), which only the launcher uses. The game menu (Esc) has the same six sliders, applied at
once and kept in `launcher.json` for the next game (the open launcher takes them when the game
ends). `--sound-check` alone starts the sound engine without a window and prints whether it
plays, and on which device, or why it is silent.

## The new-age dialog (task 133)

When the person's player reaches a new age, the age's main theme plays (`docs/music.md`, "In the
game") and a dialog tells the age's story, drawn by the HUD (raylib) over everything:

- the world and the HUD dimmed; a navy panel with the gold frame and an inner gold line, 820
  design pixels wide, in the middle of the screen;
- "AGE 4 OF 13 · HISTORY" in cyan (the age's ordinal, the last ordinal, its era from the
  rules); the age's name from the rules ("Enlightenment Age") large in gold; its subtitle from
  `docs/ages-story.md` ("Reason against darkness"); a short cyan rule;
- its story, the italic paragraph of that age in `docs/ages-story.md`, wrapped and centred in
  white; "Click or press any key to continue" in grey.

The subtitles, stories and each age's music are in `app/assets/text/ages.toml`, embedded and
read by ordinal (`rom-app/src/ages.rs`); a test keeps it in step with the document. The
simulation thread opens the dialog when the player's age changes (never at the start of a
match: the starting age's theme plays without it) and publishes it in `HudSnapshot::age_dialog`;
a click anywhere or any key (modifiers aside) closes it and does nothing else, and it closes by
itself after five seconds of real time, whatever the game speed and even while the match is held
(task 247). In a standalone
interactive game it **holds the match** while open, as the menu does (no tick runs; the music
plays on); in a network match it never holds (the match is everyone's), and a scripted, timed
(`--bench`) or screenshot run is not held either. An age reached while the dialog is open
replaces it.

Screenshots: `img/133-new-age-dialog.png` (`tasks/133-new-age-script.txt`), the mixer in the
launcher's Sound group (`img/133-launcher-mixer.png`, an old `launcher.json` of effects 60, voice
80, ambience 40 read as units 60, buildings 60, environment 40), the home screen's Music switch
(`img/133-launcher-music.png`) and the game menu's mixer (`img/133-match-mixer.png`).

## Curfew (task 184)

Owner, 2026-11-29: "curfew should also be clearly displayed on the game screen ( maybe on the top
part of the HUD ), it should display the start time and end time of the current curfew period and
maybe also the time remaiing from the curfew, when not in curfew it should display the upcoming
curfew time and the time remaining. curfew start and end should be announced also by sound both
5 minutes before and at the start time."

- **The panel** (`HudSnapshot::curfew`, `HudPainter::curfew`), shown whenever the match has a
  curfew roster (`docs/network.md`, "Curfew"): a plate of the HUD's artwork centred under the
  title emblem (design 576, 138, 520 × 34 of the top group), clear of the resources at the left
  and the rankings at the right; the ascension banner moves below it. The plate is
  `chrome/curfew` (navy, gold bevel, cyan line) and `chrome/curfew_on` (deep red, amber line)
  while a curfew is in force, with the no-fighting mark `icons/curfew` (crossed swords under a red
  bar) at its left (`assets/hud/generate.py`).
  - During a curfew, in amber: "CURFEW · Tue 22:00 – Wed 07:00 UTC · 3 h 12 min left".
  - Outside one, in white: "Next curfew · Tue 22:00 – Wed 07:00 UTC · in 5 h 40 min".
  - Times in UTC; the time left in hours and minutes, in minutes and seconds under ten minutes
    ("4 min 55 s"). The state is the match's (the leader's switch), the times are the roster's at
    this machine's clock; when they differ: "CURFEW · … · ending", "Next curfew · … · starting".
  - Its text comes from `rom_match::curfew::panel` (pure, unit-tested; `rom-app/src/curfew_view.rs`
    fills the snapshot); the countdown keeps moving while the world stands still (paused, the
    menu open), refreshed twice a second. It is not a HUD surface: the pointer passes through.
- **The cues**, from the roster and this machine's UTC clock (`rom_match::curfew::cues_between`),
  each with a notice on the event line:
  - 5 minutes before a curfew starts: "Curfew starts in 5 minutes", `ui.curfew_start` quieter;
  - at the start: "Curfew has started — no attacks until 07:00 UTC", `ui.curfew_start`;
  - 5 minutes before it ends: "Curfew ends in 5 minutes", `ui.curfew_end` quieter;
  - at the end: "Curfew is over", `ui.curfew_end`.
  A warning of a start is not given while the curfew before it is still on; a cue more than two
  minutes old (a machine that slept) is not played late, and nothing is announced at the first
  look when a match opens.
  The roster is the one in force in the world, read every loop turn, as the panel's is: when the
  operator changes it during play (task 188, `docs/network.md`), the cues follow the new roster
  from the look that sees it, with nothing announced for a moment already past; a match that
  started without a roster gets the panel and the cues once one arrives.
- **The sounds** (`docs/sound.md`): `ui.curfew_start`, an evening bell tolling twice and falling
  a fifth over a soft low hum, and `ui.curfew_end`, three bright bells rising; at the alerts'
  level (0.6) and the warnings at half of it (0.3), in the Announcements category.

Screenshots (`--universe --seed 1 --players 2 --sun fixed --size 1280x800`, a roster chosen around
the moment of the shot): `img/184-curfew-on.png` (a curfew in force) and `img/184-curfew-next.png`
(the countdown to the next); `img/184-setup.png` is the Play form with a roster.

## Diplomacy panel (task 196)

The DIPLOMACY button beside the clock opens and closes it; its X closes it too. It stands where
the rankings do (right edge, under the top bar, 420 design pixels wide), and the rankings are
hidden while it is open. A dark plate with the gold frame of the HUD's panels, the title
DIPLOMACY, then lines of 24 design pixels, as many as fit above the bottom-right panels:

- *Teams are fixed for this match* when the setup forbade switching, or *Only players in the match
  switch teams* for the defeated and the ascended;
- **REQUESTS TO YOUR TEAM**: each standing request the person may answer, "Name asks to join ·
  1:52" in the asking player's colour, with **ACCEPT** and **DECLINE**;
- **YOUR TEAM**: "Team 2: You, Name" (a team the setup offers is named; a team of one is its
  players' names), with **LEAVE** when someone else is in it; the person's own request, "You asked
  to join … · 1:40", and any truce with former teammates, "Truce with Name: 0:45", in amber;
- **OTHER TEAMS**: each other team with a playing member, in its first player's colour, with **ASK
  TO JOIN**, or "· asked" while the person's request to it stands.

Headings stand over a faint gold band. Buttons are framed plates at the end of their line, lit
when the pointer is on them; a click gives the person's ordinary order (`docs/network.md`,
"Switching teams during a match") and the event line says what was done, or why the simulation
refused it. Every edition shows the whole panel. A script opens it with `hud top 0` and presses
its n-th button with `hud diplomacy n` (`docs/tasks/196-team-switching-script.txt`).
Pictures: `img/196-diplomacy-request.png` (two requests to the person's team, the other teams with
ASK TO JOIN) and `img/196-diplomacy-accepted.png` (after ACCEPT: a team of three with LEAVE; the
computer that joined accepted the other request itself).

## Assistant panel (task 193)

The computer assistant (`docs/computer-player.md`, "Computer-assisted affairs") is set from a small
panel under the caps block, in the top group's design pixels at 20, 136, 540 wide: a dark plate
with the gold frame of the HUD's panels, the title ASSISTANT and a fold button (`-`, `+` when
folded) at its right, then two rows of three toggles, each a label and a button with its value:

| Row | Toggles |
| --- | --- |
| 1 | **Civilian** ON/OFF · **Research** YES/NO (research and the ages too) · **New cities** YES/NO |
| 2 | **Defense** ON/OFF · **Pace** the difficulty's name (each press the next, by rank) · **Reserve** 0, 100, 200, 500, 1000, 2000, 5000, 10000 of every resource |
| 3 (open-world network matches only, task 261) | **While I am away** CIVIL ON/OFF · **New cities** YES/NO · **Defense** ON/OFF: what the server's adviser runs for the person while they are disconnected; every affair off by default |

A button whose value is on is drawn lit green, a label of a toggle that is on white, the rest
muted; the hovered button is brighter. A press changes the setting at once and the event line says
so ("Civilian affairs assistant on"); no order is given. Folded, only the title shows, with what is
on: "ASSISTANT · CIVIL ON · DEFENSE OFF". When civilian affairs wait for a new city the person has
not allowed (the town's sites are full, and wealth comes only from trade between cities), the
title adds "· TOWN FULL: ALLOW NEW CITIES" and the event line says so once. The panel is shown while the person plays (not after
defeat or ascension, not when an autopilot plays the seat) in builds with the `assist` feature, which
is on by default; the free build without it (`--no-default-features`) shows nothing. A script
presses the n-th toggle with `hud assist n` and the fold button with `hud assist-fold`.
A script closes the new-age dialog with `age-close`. Pictures: `img/193-assistant-panel.png` (the
panel with civilian affairs on), `img/193-assistant-wants-city.png` (the title asking for new
cities, `tasks/193-assistant-hint-script.txt`) and `img/193-assistant-town.png` (two towns the
assistant built and the Classical Age it reached in sixteen game minutes).

The third row (task 261, `docs/network.md`, "The away adviser") does not set this machine's
assistant: each press goes to the server (`AwayAdviser`), which keeps it with the seat and tells it
back when the person comes into the match, so the row shows what the server will do. The event
line says "While you are away the server's adviser runs: civilian, defence" (or "nothing plays your
domain"); folded, the title adds "· AWAY ADVISER ON". Its toggles are `hud assist 6` to `8`.
Picture: `img/261-away-adviser-panel.png`.

## Capital succession and Make capital (task 221)

- **Make capital.** A selected own complete city that is not the capital shows a crowned
  button on its ORDER tab (the first free of slots Z, X, C): "Make capital (3 min)", its price
  in the help line (300 wealth and 150 knowledge × the age's price factor) and two lines over it
  (the wait during which the old capital stays, the 20-minute wait before the next move).
  While a move is under way, or the cooldown runs, the button is locked and says how long is
  left; a refusal names its reason ("Your capital moved lately: next move in 12:30").
- **Banner** (the ascension banner's place under the title): "CAPITAL MOVING TO OSTIA 02:41"
  in gold while a move is under way, and "CAPITAL LOST: -20 % income, +25 % research time
  04:58" in amber while the penalty lasts (from the rows of the timed effect).
- **Event line.** When the capital changes: "Roma has fallen: Ostia is your new capital" (the old
  capital was taken or destroyed) or "Ostia is your new capital" (a move finished); clicking the
  line flies to the new capital. Built in `rom-app/src/capital_view.rs` (`CapitalNotices`, read by
  the space view's notices).
- **Help line** of a capital: see "Capital markers" above.

Screenshots (`rise-of-man --universe --seed 1 --players 2 --ai none --sun fixed --size
1280x800`): `img/221-make-capital.png` (`tasks/221-make-capital-script.txt`: a second city
selected, the pointer on Make capital) and `img/221-new-capital.png`
(`tasks/221-capital-falls-script.txt`: tanks of player two bring Roma down; Ostia carries the
crowned emblem, the event line and the banner say why).

## The journey and the avatar's marker (task 253)

- **Journey caption.** While the camera flies to the person's avatar on Empyrean (or back to a
  new home after a descent; `app/docs/ascended-play.md`, section 1, "Presentation") a panel under
  the title, below the banner, names where it goes in large gold letters ("Ascending to
  Empyrean, at the galactic centre") over "Any key or click skips" in grey. Any key, click or
  wheel step ends the flight at once and does nothing else.
- **Beacon and edge arrow.** Over the world and under the HUD: a column of light rising 150
  pixels (at HUD scale 1) from a ring on the ground under the avatar, in the player's colour,
  with a ripple spreading from the ring once a second; not hidden by terrain, faint on the far
  side of the planet, kept from street level to the system view. Off the picture, a filled
  arrow in the player's colour stands 18 pixels inside the edge of the world area on the line
  from its middle toward the avatar (behind the camera too). Not drawn during a journey's
  flight (the arrow), under direct control, or beyond the system view.
- **Minimap.** On Empyrean's minimap the avatar is a 7-pixel dot in the player's colour inside
  a dark outline, with a bright ring and a ripple, drawn over every other mark.
- **Grace.** Over every avatar in its arrival grace (task 252), any player's: a bubble of at
  least 20 pixels (at HUD scale 1) or one tile, a little above the ground, filled faintly in a
  pale tone of its player's colour, its rim breathing and three white glints sweeping round it;
  drawn with the beacon, over the world, up to the system view, not on the far side of the
  planet. The person's own grace adds a line to the banner under the title, "Protected: 4:59" in
  pale cyan (game time, rounded up; `journey_view::protected_line`).
- **FIND MY AVATAR (F10).** A framed button over the world just above the minimap (design rect
  715, 616, 190, 26 of the bottom-centre group), shown while the person has an avatar, cyan
  framed, gold under the pointer. A click or F10 flies the camera to the avatar and selects it.
  The game menu's key line names F10. Script: `hud find-avatar 0`.

Pictures (`rise-of-man --universe --seed 1 --players 2 --ai balanced:moderate --sun fixed --size
1280x800`, `tasks/253-journey-script.txt`): the journey, `img/253-journey-1-home-planet.png`
(leaving the home planet, the caption under the title), `-2-star-map.png` (the star map),
`-3-galactic-centre.png` (the black hole, Empyrean labelled "You (good)") and `-4-arrival.png`
(framed on the selected avatar under its beacon); `img/253-beacon-close.png` (the ring, its
ripple and the column at the avatar, close), `img/253-beacon-system-view.png` (the beacon on
Empyrean in the black hole's system), `img/253-find-avatar.png` (the button pressed from the
system view: the descent, without a caption), `img/253-find-avatar-button.png` (the button over
the minimap, the avatar's dot at the minimap's left edge); `tasks/253-edge-arrow-script.txt`:
`img/253-edge-arrow.png` (the globe turned away, the arrow at the right edge points to the
avatar); `img/253-grace.png` and `img/253-grace-close.png` (`tasks/253-journey-script.txt`
after the arrival: "Protected: 3:35" under the title, the shield over the avatar, 552 hit
points).

## The jump inhibitor notice (task 257)

An enemy jump inhibitor's field (`world-model.md`, "Jump inhibitors") makes ships fly out of it
before they jump and come in at its boundary. The person is told so plainly:

- **The notice.** The first time ships of the person fly out of, into or through an enemy field
  (a field leg begins), a dialog opens over the world, drawn as the ascension dialog is (dimmed
  world, gold double frame): the title **Enemy jump inhibitor**; a paragraph, "Romans (2) hold a
  12-tile field around Sol III (wider orbit) with a jump inhibitor. Your ships cannot jump inside
  it: they fly out of it first (about 6 s here), charge 50 % longer in the Sol system, and come in
  at its edge too. Ships jumping in close to Sol III are struck for 1 000 hit points." (for the
  solar tier: "hold the whole Sol system (solar field) … they fly to the edge of the system first
  … come in at the edge too"); **What to do**: "Destroy the inhibitor: bombard it with cruisers
  or battleships, or land troops from a transport." and "Or jump to the edge or to another planet
  of the system, out of its strike." Buttons: **Show the inhibitor** (the camera flies to it, as
  the journey does), **Select ships to attack it** (selects the person's ships in that system;
  "You have no ships in that system" otherwise) and **OK**. Each closes the dialog. It opens once
  per system and inhibitor; another system or a new inhibitor shows it again. It does not pause
  the match. Script: `hud inhibitor-notice` opens it for the first enemy field that holds the
  person; `hud notice <index>` presses a button.
- **The event line** gains a line each time the rule applies to an order (ships ordered together
  are told once): "Ships flying to the edge of Sol to jump (enemy inhibitor)", "Ships flying out of
  the field around Sol III to jump (enemy inhibitor)", "Ships flying in from the edge of Sol (enemy
  inhibitor)". Clicking it goes to the ship.
- **The ship's card** on a field leg: "Flying to the system edge to jump: 32 s", "Flying out of
  the inhibitor field to jump: 6 s", "Flying in from the edge: 20 s".
- **The inhibitor's card** names its tier and radius, what it does and the research that widens
  it: "Field: wider orbit, 12 tiles around Sol III · enemy ships neither jump out of nor into it,
  and charge 50 % longer in this system · a jump aimed near its planet is struck for 1000 hit
  points · Solar Inhibition Field widens it". Its research page holds the two field researches.
- **The rings.** In the system view each field the person knows of (its own, an ally's, or one on
  ground it has explored) is a faint ring in the owner's colour (red for an enemy's) about the
  planet, at the scale ships beside the planet are drawn; a solar field is the ring at the
  system's rim. The pointer on a ring shows "Jump inhibitor field (Romans): wider orbit, 12 tiles".
- **The star map's hover** over a held system names the field and the rule in one line, then the
  strike: "Romans (2) hold a 12-tile field around Sol III (wider orbit) with a jump inhibitor" /
  "Your ships fly out of it to jump and come in at its edge, charging 50 % longer here · Your
  ships jumping in near its planet are struck for 1000 hit points".

Pictures (`rise-of-man --universe --seed 1 --players 2 --ai none --sun fixed --view system,home
--size 1280x800 --script <script>`, the `--after` in each script): `img/257-notice.png`
(`tasks/257-notice-script.txt`: two frigates leave a planetary field, the notice open),
`img/257-flying-to-the-edge.png` (`tasks/257-fly-out-script.txt`: a solar field, the frigate on
its way to the edge, its card "Flying to the system edge to jump: 32 s", the hover's help in the
help line), `img/257-flying-in-from-the-edge.png` (`tasks/257-fly-in-script.txt`: the frigate
came out at the edge, struck to 300 hit points, "Flying in from the edge: 17 s"),
`img/257-star-map-hover.png` (`tasks/257-star-map-script.txt`: the hover over the held home
system at the cluster view, a wider orbit field), `img/257-ring-planetary.png`,
`img/257-ring-wider-orbit.png` (the pointer on the ring: "Jump inhibitor field (Humanity): wider
orbit, 12 tiles") and `img/257-ring-solar.png` (`tasks/257-ring-*-script.txt`: an ally's field
in blue at each tier), `img/257-inhibitor-card.png` (`tasks/257-card-script.txt`: player one's
own inhibitor selected, "Field: wider orbit, 12 tiles around Beta Trianguli I", its research
page).
