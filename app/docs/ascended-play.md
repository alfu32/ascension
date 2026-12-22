# Ascended play: avatars, the good and the evil path, stellarators

The owner, chat 2026-12-09, changes what an ascended player does (tasks 232–236). It replaces
parts of `docs/ascension.md` (task 76) and builds on `docs/bringing-life.md` (task 77). The
owner's words, kept:

> - the planet orbiting the blackhole has geography and climate.
> - the ascended player can pick a single unit type to represent their avatar on the planet.
> - on the ascended planet the ascended players avatar can interact with each other, the game
>   is played in FPV as well as god-view
> - on the ascended planet a player can be eliminated by another player if their avatar is
>   killed.
> - the planet itself heals the avatar
>
> upon ascension the player must choose if they are going to be good or evil.
> - the ascended player that chooses the good can pick a planet body to terraform, if they
>   evolve spiritually they can create planet bodies, and finally stars. the spiritual evolution
>   happens by the number of their creations: terraform 5 planet bodies: unlock planet creation.
>   create and terraform another 5: they unlock the power to create stars. create 5 star
>   systems: they win the game.
> - the ascended player that picks the evil side cannot terraform but can use their powers to
>   destroy cities, planets, stars (with a long cooldown period). their powers evolve in
>   function of what they destroy: 5 cities destroyed give them the power of planetary
>   destruction; 5 planets destroyed they gain the power of solar destruction; 5 solar systems
>   destroyed they win the game.
>
> in the meantime their avatar remains on the darkstar planet and can be eliminated.
> after ascension they can still interact with their allies (and help them).
>
> the good ascended can put star rings on planets [...]

And later: "ascended beings can only be killed by other ascended beings".

The owner's answers the same day:
- **An ascended victory ends the match** for everyone.
- **Destruction takes everything on the target**, home worlds included.
- **Descending stays.**
- **The ring is a stellarator**, a real word for a twisted-coil device. It is not named or styled
  after any fiction.

Numbers marked *(constant)* are `game_constant` rows with the value proposed here; the owner
tunes them.

## 1. The ascended planet (task 232)

- **Empyrean gets a surface.**
  - It is the planet circling the black hole at the galactic centre (`docs/ascension.md`, "The
    celestial home").
  - It becomes a planet with geography and climate: a cube-sphere surface made by `rom-mapgen`
    before play, like a habitable planet's, the size of a small habitable planet.
  - It has land, seas, relief and biomes, but no deposits and no cities.
  - The climate model (`docs/climate-model.md`) draws its seasons, snow and clouds.
  - No route joins its system. Only avatars live there, and nothing material reaches it.
- **The avatar.**
  - On ascending, the player picks **one unit type** to represent it: any land unit its
    faction could train at that moment, so no aircraft, ships or spacecraft.
  - One unit of that type stands on Empyrean, at a spawn point spread from the other avatars'.
  - It has the type's stats with every modifier the player held when it ascended, frozen.
  - It moves and fights by ordinary orders. It is played from above (the god view) or in first
    person through direct control (`docs/direct-control.md`).
  - Only an ascended player has an avatar, and an avatar never leaves Empyrean.
- **Only ascended beings can kill ascended beings.**
  - An avatar takes damage only from another avatar.
  - No material unit, building or power can touch it, and nothing material can reach Empyrean
    anyway.
  - The galactic-centre system, its black hole and Empyrean cannot be destroyed (section 3).
- **Healing.** The planet heals an avatar by `ascended.avatar_heal_pct` = 2 % of its hit points
  per game second *(constant)*, in combat too.
- **Hit points (task 252).** An avatar's maximum hit points are its type's frozen stats times
  `ascended.avatar_hp_pct` = 300 % *(constant)*, set when it appears (it starts full) and kept
  when technologies change the type's. The heal scales with the new maximum.
- **Arrival grace (task 252).**
  - A new avatar cannot be harmed for `ascended.avatar_grace_ticks` = 6000 ticks (5 game
    minutes) *(constant)* from the tick it appears, so that an ascended player already on the
    planet cannot kill a newcomer who has not yet looked around.
  - The grace ends at once, for good, when the protected avatar itself fires on another avatar
    (or at the ground), so a protected avatar never strikes without risk.
  - The tick it ends on is kept in the ascended path (`grace_end_tick`, save format 41), so
    saves keep it; descending and ascending again makes a new avatar with a new grace.
  - The views read the ticks left from `World::grace_ticks_left(entity)` (0 when none).
- **Elimination.**
  - An ascended player whose avatar is killed is **defeated**: the status `Defeated`, with the
    defeat tick and the killer in the tally.
  - This replaces "an ascended player is never defeated". An ascended player otherwise still
    counts in no victory check of the material game.
  - The match-end rules (`docs/ascension.md`, "How a match ends") apply unchanged. An ascended
    human is in the match until its avatar dies.
- **The side.**
  - On ascending the player chooses **good** or **evil**, once, in the same dialog as the
    avatar.
  - The choice is shown in the diplomacy tab and on the residence.
  - A computer player chooses by `rom-ai` (task 236).
- **Allies.**
  - An ascended player keeps its alliances, its chat and the shared view.
  - Its powers may be used for its allies: the good may terraform and place stellarators where
    its allies live; the evil may target only players it is not allied with.
  - Its avatars and its allies' avatars do not fight.
- **Descending.**
  - Descending stays as it is today.
  - The avatar leaves Empyrean, and the side and the progression counters (sections 2 and 3)
    end.
  - What the player created or destroyed stays as it is in the world.
  - A later ascension chooses again and starts from zero.
- **Presentation (task 253, issue #251).** Nothing here changes the game; the camera gives no
  order.
  - **The journey.** When the person's avatar appears on Empyrean the camera flies there in one
    readable move of about eight seconds: it leaves the home planet and rises to the star map
    (2 s), crosses to the galactic centre (2 s), comes in until the black hole and Empyrean
    show (2 s), and descends onto the planet (2 s), ending framed on the avatar at the usual
    play distance (48 tiles, the first view of a match). A caption under the title says where
    it goes ("Ascending to Empyrean, at the galactic centre"); any key, click or wheel step
    skips to the end. The match keeps running meanwhile. The avatar is selected, so orders can
    be given at once. A player who descends gets the same journey back to its new home
    ("Descending to …"). The age's zoom cap does not hold the journey back. Under the camera
    director (an autopilot's film) there is no journey: the director has its own shots.
  - **The marker.** The person's own avatar carries a beacon: a column of light rising from a
    ring on the ground, in the player's colour, with a ripple spreading from the ring. It is
    drawn over the picture, so no hill or forest hides it, at one size on screen from the
    ground to the system view (faint on the far side of the planet). When the avatar is off
    the picture an arrow at the edge of the world area points to it. A larger dot with a ring
    and a ripple marks it on Empyrean's minimap. Other avatars have no beacon.
  - **Find my avatar.** A button over the minimap, "FIND MY AVATAR (F10)", and the F10 key fly
    the camera to the avatar (the same journey, without a caption, only the descent when the
    camera is over Empyrean already) and select it.
  - **The grace.** While an avatar is in its arrival grace (task 252) a soft shield shimmers
    over it: a faint bubble in a pale tone of its player's colour, its rim breathing and three
    glints sweeping round it. Every avatar in its grace shows it, not only the person's own, so
    attackers know. The person's own grace counts down in the banner under the title,
    "Protected: 4:59" (game time, rounded up), until it ends or the avatar fires.
  - Built in `rom-render` (`zoom/journey.rs`: the journey's phases on the zoom camera;
    `beacon.rs`: the beacon, the edge arrow and the grace shield) and `rom-app` (`journey_view.rs`: when a
    journey starts, the HUD's beacon, button and caption).

## 2. The good path (task 233)

- **Terraform.**
  - Terraforming is bringing a resource body to life and painting it (`docs/bringing-life.md`),
    for the good only.
  - A body counts as **terraformed** when it is brought to life.
  - Once `ascended.good_terraform_n` = 5 bodies are terraformed *(constant)*, the power to
    **create planet bodies** opens.
  - On a map with fewer bodies than that, terraforming every one of them also opens it.
- **Create a planet body.**
  - Its target is a free orbit in any star system except the galactic centre.
  - The new body has a dormant surface (barren, `life_n`) and can be brought to life.
  - A created body that is then brought to life counts toward the next power.
  - Once `ascended.good_create_n` = 5 created bodies have been brought to life *(constant)*, the
    power to **create stars** opens.
- **Create a star.**
  - Its target is a point on the star map, at least the match's minimum system spacing from
    every system.
  - It makes a new star system there with a star of a kind drawn deterministically from the
    match's seed and the tick.
  - The system has no planets; the good may create them.
  - It is joined to the jump network by routes to its nearest systems, by the rule the map uses
    (task 59).
  - **`ascended.good_star_n` = 5 star systems created wins the match** *(constant)*, with the
    new end reason `AscendedVictory { player }`. Everyone gets the end dialog and the report,
    and humans may keep playing as today.
- **Cooldowns.** Creating has a cooldown too:
  - `ascended.create_body_cooldown` = 6 000 ticks;
  - `ascended.create_star_cooldown` = 12 000 ticks *(constants)*.
- **As built (task 233).**
  - Both powers are orders without an executor, applied when submitted (as a city's rename):
    `create_body` targets the point of a system's plane, `create_star` carries the star-map
    point `x,y,z` (catalogue map units) in its text. The palette of an ascended player of the
    good shows *Create a planet body* and *Create a star* beside *Bring life*, each with its
    counter, locked with the counter it waits for, or with the time left while it cools down.
  - A free orbit is at least `ascended.orbit_clearance` (3 tiles of the system's plane) from
    the star and from every other body's orbit, and within the system's reach (its outermost
    orbit). The body is named after its star with the lowest free Roman numeral ("Sol VI").
    Its dormant surface is the match's first dormant surface (size and ground).
  - A star stands at least `ascended.star_spacing` (60 map units) from every system, within
    the star map. It is named "Nova I", "Nova II" and so on, belongs to the cluster of its
    nearest system, and is joined to its nearest system and to every system the map's route
    rule (the relative neighbourhood with the route clearance, `rom_geo::starmap`) allows; the
    galactic centre is never joined. Its kind comes from the match's random generator, its plane
    is laid out for `ascended.star_reach` = 12 000 system units so bodies may be created there.
    The point is picked in the cluster view of the star map.
  - With fewer resource bodies on the map than `ascended.good_terraform_n`, the count needed is
    the number of resource bodies the map was made with (created ones excluded). A body another
    player of the good created counts as terraformed for whoever brings it to life, but as a
    creation only for its creator.
  - The fifth star ends the match with `AscendedVictory { player }` in any match (with or
    without humans); every human not defeated may keep playing. Every player is told on the
    event line when a body or a star is created, a power opens, an avatar falls ("<player>'s
    avatar has fallen to <killer>") and the match is won. The residence domes on Empyrean carry
    a small mark of their side (pale gold for the good, dark red for the evil), and the
    residents list and the diplomacy tab show the good's counters.

## 3. The evil path (task 234)

The evil cannot terraform, paint or create.

- **Destroy a city.**
  - Its target is any city of a player the evil is not allied with.
  - The city and everything in its area are destroyed: buildings leave ruins, and units inside
    the area die.
  - Cooldown: `ascended.destroy_city_cooldown` = 12 000 ticks (10 game minutes) *(constant)*.
  - After `ascended.evil_city_n` = 5 cities, **planetary destruction** opens.
- **Destroy a planet.**
  - Its target is any planet or resource body except Empyrean.
  - Everything on it and in its orbit is lost: cities, units, buildings, ships and claims.
  - The body leaves its system (it is drawn as a debris ring that fades).
  - Home worlds are included.
  - Cooldown: `ascended.destroy_planet_cooldown` = 36 000 ticks (30 game minutes) *(constant)*.
  - After `ascended.evil_planet_n` = 5 planets, **solar destruction** opens.
- **Destroy a star system.**
  - Its target is any system except the galactic centre.
  - Every body in the system and every ship in its space is lost, and its routes close.
  - Cooldown: `ascended.destroy_star_cooldown` = 72 000 ticks (one game hour) *(constant)*.
  - **`ascended.evil_star_n` = 5 systems destroyed wins the match**, with the end reason
    `AscendedVictory { player }`.
- **Defeat by destruction.** A player left with nothing goes through the ordinary defeat
  checks.
- **Warning.** Every player is told when a power is used, by an event line and the trace on
  the star map, as for an ascension project.
- **A destroyed city or planet counts once**, whoever had it.
- **As built (task 234).**
  - The three powers are orders without an executor: `destroy_city` targets the city,
    `destroy_planet` the body's marker in its system's plane, `destroy_star` a point of the
    system's plane. They are checked when given and applied at the start of the next tick, in
    the order given; a player has one power waiting at most. The palette of an ascended player of
    the evil shows *Destroy a city*, *Destroy a planet or a resource body* and *Destroy a star
    system* beside *Descend*, each with its counter ("Cities 2/5"), locked with the counter it
    waits for, or with the time left while it cools down. With a power in hand the person
    right-clicks a city (or the ground of its area), a body, or a system on the star map or in
    its view.
  - A city's area is its economic radius, and every building assigned to the city counts with
    it. Everything there that belongs to a player dies, whoever owns it; nodes of nature stay,
    and so do avatars (only ascended beings harm ascended beings). Finished buildings leave
    ruins and their collapse is shown as for any building destroyed.
  - A planet or a resource body leaves with its surface, everything on it and in its orbit, the
    claims on it and its life if it was brought to life; a home world is no longer anyone's
    home. A system leaves with every body, every ship in its plane and every ship in transit to
    or from it; its routes and its constellation lines close. Orders, rally points, remembered
    capitals and alerts that pointed there are forgotten.
  - Never a target: Empyrean, the black hole and the galactic centre's system, and a star on its
    own (a star goes only with its system). A target where an ally of the evil has anything (on
    the body, in its orbit, in the system's plane or in transit, or a claim) is refused, as is a
    city of an ally.
  - A player left with no city and no unit is defeated under every elimination rule once
    something has been destroyed (under the capital rules too: a player whose capital was
    destroyed with everything else has nothing left to lose). The fifth system ends the match
    with `AscendedVictory { player }`.
  - Ids of destroyed bodies and systems are never given again; a created star takes the lowest
    "Nova" numeral no live or destroyed system holds.
  - Every player is told: an event line for each city ("<player> has destroyed the city of
    <owner> <name> (2 of 5)", "... destroyed your city ..." to its owner), each planet and each
    system, each power that opens and the victory; the star map writes the destruction beside
    the system for two game minutes, in the destroyer's colour. A destroyed body leaves a ring of
    debris in its system view that spreads and fades over five game minutes; a destroyed system
    stays on the star map, its star reddening into a dim ember over two game minutes with a
    spreading ring of its last light, labelled "(destroyed)", and can no longer be picked. A
    camera on a destroyed planet stands back to its system; a camera in a destroyed system
    stands back to the star map.

## 4. The stellarator (task 235)

- **What it is.**
  - In this universe a stellarator twists space-time so that travel from point to point takes
    no time and distorts no time.
  - It is a large neutral building: a knotted, twisted conduit on a ring-shaped base, like the
    fusion device of that name.
  - The opening lets every unit pass except spacecraft.
  - Its footprint is the smallest square whose opening clears the largest land or air unit's
    model; the task measures it.
  - **Dialing** (owner, 2026-12-09): the sections of the knot light up one after another along
    the conduit until the whole knot glows.
  - **An open link**: the space inside the knot is lensed, so the view through it bends as if
    seen through a lens. A shimmer like light on moving water runs over it.
  - The same light and lensing show on the receiving stellarator.
  - All of this is presentation; the HD edition may add to it through a hook.
- **The name.** "Stellarator" is ordinary scientific vocabulary: the twisted-coil fusion device,
  Lyman Spitzer, 1951. No game or fiction uses it for a portal. A small homebrew game carries
  the word as its title, which is no conflict for a device name. Do not borrow the look or the
  sounds of any fictional gate.
- **Placing.**
  - Only the good may place one, on open land of any planet with a surface (habitable, or
    brought to life), clear of buildings.
  - It costs nothing. Cooldown: `ascended.stellarator_cooldown` = 0 *(constant, task 254: the
    mechanism stays, the wait is none)*.
- **Use.**
  - Every player may use every stellarator; it belongs to no one.
  - Owner, issue #235: every star system has an **address**, three symbols 0-9A-Z from its
    position. A selected stellarator shows a **dial pad**; the player dials an address, at
    first at random, and falls onto a stellarator when one stands in that system. An
    **upgrade** searches the stellarators and makes the **address book**; without it the book
    holds the addresses the player found. With more than one stellarator in the system, the
    link goes to any of them at random.
  - **Dialing** opens a link from this stellarator to one of the dialed system:
    - the dialing stellarator must be idle;
    - the one that answers must be idle, so neither dialing nor receiving;
    - the link belongs to the dialing player.
  - The receiving stellarator becomes **active** and cannot dial out while the link is open.
  - Only the dialing side can close the link, by its player or by the time limit.
  - The link closes by itself after **two revolutions**, 2 × `world.day_ticks` = 12 000 ticks
    *(constant `stellarator.link_days` = 2)*.
- **Travel.**
  - While a link is open, units ordered into the dialing stellarator come out at the receiving
    one.
  - They step out at the far side's exit, on the first free tiles, at the next tick, with no
    travel time.
  - Travel is one way, from the dialing side (owner, issue #235: "travel cannot be 2 way").
  - A unit is sent through the stellarator by an explicit order (a "go through" target on the
    stellarator). The pathfinder does not plan routes through stellarators in this task.
- **Saved and deterministic.** Links, timers and placements are state, hashed and saved.
- **As built (task 235).**
  - **The building.** `bld.stellarator` (a wonder of 10 000 hit points that nothing produces;
    its component row `et_stellarator` marks it) belongs to nobody: it stands for nature
    (player 0), cannot be attacked, is never hurt by splash or by ascended beings, and goes only
    with its planet (a planet destroyed by the evil takes its stellarators and their links).
  - **Footprint, measured.** The widest land or air models are the bomber (4.0 tiles across,
    2.2 high), the strategic bomber (3.9 by 2.5) and the flak gun (2.3 by 2.1); the tallest the
    laser battery (1.4 across, 3.9 high) and the howitzer (2.1 by 2.6). The clear opening is a
    circle of radius 2.9 tiles whose centre stands 2.0 tiles above the ground
    (`et_stellarator.opening_radius` = 2 900, `opening_height` = 2 000 milli-tiles): 4.2 tiles
    wide on the ground, 4.9 tiles high, 5.8 across at its widest, so the bomber passes with its
    wings level at its full height and the laser battery with room over it. The coil round it is
    a (3, 10) torus knot (it runs round the ring three times and winds ten times round its core)
    of radius 3.45 tiles, winding 0.35 tiles out from the core; the coil is a flat band of
    rectangular section (owner, issue #235), 0.48 tiles wide across the vessel's surface and 0.28
    tiles high away from it: 2.91 tiles from the centre at the least and 3.97 at most, so the
    smallest square is **8 by 8 tiles**, the spaceport's
    size (the largest footprint stays 8). Its lower part is buried; it stands on a paved apron
    7.8 by 6.6 tiles with ramps front and back (a building covers most of its footprint), with
    two cradles and lights; the band's two narrow edges wear the owner's colour (the neutral
    player's, as it belongs to no one). Model: `bld.stellarator@galactic` (a look of the
    Age of Galactic War, which the last age, its first, shows too, as every look of that age),
    the coil a free-form part (`assets/models/bld.stellarator@galactic/knot.mesh`, written by a
    script: 180 sections of the band and a glass vessel of 24 near, 36 sections of the band's
    two broad sides far, within the building budgets of 1 500 and 300 triangles).
  - **Placing.** `place_stellarator` is an order without an executor: a point and a facing
    (snapped to 45°; the ring's front, where travellers come out, is the side the facing turns
    to). It is checked and applied at once: an ascended player of the good whose wait
    (`ascended.stellarator_cooldown`, 0 since task 254) is over; open land of a habitable planet
    or of a body brought to life (never Empyrean, never a star system's plane), clear of
    buildings and on passable ground, as a building's placement; no territory rule (it belongs to
    nobody). Any planet of any player counts, home worlds included, explored or not, terraformed
    or not (owner, issue #252, task 254), and one may follow another at once. The
    palette of the good shows *Place a stellarator* beside its other powers; it arms a ghost the
    person turns with R and clicks down, red where it may not stand with the reason.
  - **Addresses (owner, issue #235).** Every star system has an address of three symbols from
    0-9 and A-Z, one per axis: its star-map position (x, y, z) quantised to 36 steps over the
    extent of the systems the match began with, `step = (v - min) × 36 / (max - min + 1)`, the
    symbols in that order (x first). Created stars take the same rule, clamped into that extent;
    a destroyed system keeps its address, so no other changes. When two systems fall on one code,
    the one of the lower id keeps it and the other takes the next free code above it, counting
    on from ZZZ to 000 (the systems taken in id order, so the result is the same every time). A
    world of one surface and no universe is one system at `000`. Every stellarator of a system
    shares the system's address.
  - **Dialing.** `dial_stellarator` (executor: the dialing stellarator, text: the address) may
    be given by any player still in the match, ascended players included, from an idle
    stellarator; any address of three symbols may be dialed. It dials for
    `stellarator.dial_ticks` = 100 ticks (5 game seconds; a new constant). In its last tick the
    simulation looks at the idle stellarators of the system with that address, the dialing one
    left out (its own system's others count): with one or more, its seeded random generator
    picks one (in id order, no draw when there is only one) and the link opens to it at the
    100th tick; with none, nothing answers, the dial ends and the stellarator is idle again
    (the player sees "No stellarator answered at …"). The link stays open
    `stellarator.link_days` × `world.day_ticks` = 12 000 ticks from the moment it opens and
    never closes by itself sooner. `close_stellarator` closes it (or the dial) early, only by
    the player who dialed and from the dialing side. Travel is one way.
  - **The address book.** A link that opens writes its address into the dialing player's book,
    and placing a stellarator writes its address into the placer's book at once, with or without
    the survey (task 254; state, saved and hashed).
  - **The names (task 254).** Every stellarator is named for its planet's display name, the
    system's name and the planet's numeral, as the minimap shows it ("Asellus Australis I"; a
    body brought to life uses its own name). A second or later one on the same planet adds " 2",
    " 3" and so on, in the order placed; the number is fixed at placement and stays when an
    earlier one goes. `World::stellarator_name(ring)` gives a name and
    `World::stellarator_names_at(address)` the `(ring, name)` pairs at an address, for the book
    and the label above the gate. The research **Stellarator Survey** (`tech.stellarator_survey`,
    rule `stellarator_survey`, at the spaceport in the Age of Galactic War, 950 ticks, 14 000
    wealth and 7 000 knowledge: the age and price of the Automated Route Survey, the other survey
    of the spaceport) puts into the book every address that has a stellarator, now and as new
    ones are placed. An ascended player has every technology, so its book is the survey's.
    Before a player finds or surveys any address, dialing is a guess: there are 46 656 codes and
    a match holds a few dozen systems at most (13 in a three-player universe of seed 1).
  - **The dial pad.** A selected (inspected) stellarator shows its dial pad, to any player. The
    palette's first row holds *Close the link*, *Dial* (the address typed, locked until it has
    three symbols) and *Erase*; the other twelve slots hold the symbols, each written large on
    its button, twelve to a page (0-B, C-N, O-Z), and the pages after them the address book,
    twelve entries to a page, each *Dial XYZ* (the address written on the button) with the
    system's name, one click to dial. The page's name shows the address
    typed ("Dial pad 0-B · 7T_"). While the pad is shown the keyboard types into it: 0-9 and
    A-Z, Delete erases, a fourth symbol starts a new address.
  - **Travel.** `go_through` is a unit order (movement) on a stellarator; the person gives it by
    right-clicking a stellarator with units selected. The unit walks up to the ring (an aircraft
    flies there); while its link dials it waits beside it; when it arrives with the link open it
    stands at once on the first free tiles in front of the receiving ring, turned to face out,
    and its order is done. Without a link the order ends, and the person is told to dial first.
    A receiving stellarator refuses it. Spacecraft, orbital craft, ships in orbit and units
    aboard cannot go through; everything else on the ground or in the air can. The pathfinder
    plans no route through stellarators.
  - **What players see.** While a ring dials, its knot lights up section by section (thirty
    sections along the coil, in the order the coil runs, each flaring as it lights), in cyan on
    the dialing ring and amber on the receiving one; once open, every section glows with a pulse
    running along the knot, and the opening is lensed: what lies behind it is bent toward its
    centre as through a lens, with rings and a slow swell running over it like water and a pale
    rim, on both rings. The lens grows from the centre as the link opens and fades in its last
    seconds. Every player is told when a stellarator is placed, when an address is dialed,
    when the link opens, when nothing answers and when it closes, each naming the stellarator
    ("Stellarator placed: Asellus Australis I (7T9)").
  - **Names on screen (task 255).** Each stellarator shows its name and address above its gate
    ("Asellus Australis I · 7T9") as a city name does: same style, zoom range and fading, in
    the neutral colour, seen by every player where the gate is in sight (fog hides it as it
    hides a city). The address book entry keeps "Dial 7T9" and shows the names of the
    stellarators at that address as its second line. Pictures: `docs/img/255-*.png`.
  - **HD hook.** `RenderExtension::stellarators` receives each ring at work in view (its frame,
    the dialing done, whether it receives, the time open and left, the opening) and may draw the
    lit coil and the lens itself; the lens program is `lens` for `shader` (`docs/hd-seams.md`).
  - **State.** The stellarators (who placed each and when), the links (dialing player, address,
    the stellarator that answered once it has, the ticks dialed, open and closing) and the
    address books are hashed once a stellarator exists, so matches without one keep their
    hashes; they are saved (format 40; the number of each, format 42).
  - **Pictures:** `docs/img/235-dialing.png` (the knot half lit while it dials),
    `235-link.png` (the open link, its opening lensed), `235-arrival.png` (the receiving ring
    in amber with the column just out of it), `235-dialpad.png` (the dial pad, 7T9 typed) and
    `235-addressbook.png` (the address book, 7T9 found by the link), from the scripts
    `docs/tasks/235-*-script.txt`.

## 5. Computer players (task 236)

A computer player that ascends:
- chooses its side: evil if it was facing defeat, good if it ascended with nothing left to
  gain;
- picks the strongest land unit it could train as its avatar;
- keeps its avatar near its spawn and fights avatars that come close;
- uses its powers as soon as their cooldowns allow, on the targets that bring it nearest to its
  win:
  - the good terraforms the largest bodies, then creates bodies and stars far from enemies;
  - the evil destroys the cities, planets and systems of its strongest rivals first;
- uses stellarators to send armies when a path by ground is long.

Its descent rule (`ascension.ai_descend_ticks`) applies only while it has no power to use.

- **As built (task 236).** In `rom-ai` only (`ascended.rs`, `rings.rs`); every action is an
  order, ranked in integers and id order.
  - **Choosing.** Evil while a material enemy is left (it ascended facing defeat), good when
    none is. Its avatar is the strongest of `World::avatar_choices`, an armed type before any
    unarmed, by hit points times damage a second.
  - **The avatar.** Its post is where it first stood (kept as the brain's rally point while it
    is ascended). An enemy avatar it sees within 16 tiles of the post is attacked; an idle avatar
    more than 6 tiles from the post, or one more than 24 tiles away, walks back.
  - **The good.** Each thought, as its cooldowns allow: a star (open and ready) beside a system,
    one or two spacings out on the 26 directions of a cube, the point farthest from the rivals'
    cities' systems and then nearest the other systems; a planet body (while its created bodies
    brought to life, and those still dormant, are short of `ascended.good_create_n`) on the
    innermost free orbit of the system farthest from the rivals; one body brought to life, its
    own creations first while they count, then the largest surface, one no ally draws an income
    from before one it does. It does not paint. A stellarator when its wait is over: on planets
    where players live, an ally's first, then the most cities; two at most a planet, the first
    beside a city (an ally's first), the second the farthest it may stand from the first beside a
    city, at least 48 tiles away. None on a body where nobody lives: every stellarator of a
    system answers its address, and one there would take travellers away from the planet they
    were sent to.
  - **The evil.** One power a thought: the highest that is open, ready and has a target (a star
    system, else a planet or resource body, else a city), the strongest rival's first (by what
    it holds), then where the rivals hold most; a city its owner's capital first. The
    simulation's own checks refuse allies' targets, and they are never asked.
  - **Descending.** Only when no power of its path has anything left to do: a power cooling
    down counts while a target is left for it; the stellarator does not count. The good with a
    star left to make, or the evil with a rival city, never descends.
  - **Difficulty.** Its orders are paid from the difficulty's order budget like any other, it
    thinks at the difficulty's interval, and a careless moment (`mistake_pct`) takes the
    runner-up target.
  - **Stellarators for material computer players.** Only addresses in the player's book are
    dialed (found, or every one with the Stellarator Survey); it never guesses one. A route is a
    stellarator on the army's planet, idle or dialing for the player, whose address's every other
    stellarator stands on the target's planet. The gathered main army goes through to the enemy
    world the invasion manager would invade when it is enough for it (the transports' measure),
    and joins the invasion's army there; the main army on its way across its own planet sends the
    members for which the way through is a third shorter (and the ground at least 40 tiles)
    through, three at least. Units walking to a stellarator are left to it by the other managers.
    Nothing changes in a match without a stellarator.

## Hard rules

- **Determinism, orders only.** Every power, avatar action and stellarator use is an order,
  resolved in the tick in integers and id order. Each task adds a scenario run twice with equal
  hashes.
- **Generated before play.** Empyrean's surface is made before play. Created bodies and stars,
  destructions and stellarators are edits made by orders during a match. This is the owner's
  extension of hard rule 9: they are allowed, saved and deterministic, and re-bake only what
  they touch.
- **Data, not names.** Powers, thresholds and cooldowns are `game_constant` rows. Avatar
  eligibility comes from unit classes and tags, not keys.
