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
  - It costs nothing. Cooldown: `ascended.stellarator_cooldown` = 6 000 ticks *(constant)*.
- **Use.**
  - Every player may use every stellarator; it belongs to no one.
  - A selected stellarator shows the **address book**: every other stellarator of the match,
    by planet and place.
  - **Dialing** opens a link from this stellarator to the chosen one:
    - the dialing stellarator must be idle;
    - the target must be idle, so neither dialing nor receiving;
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
  - Travel is one way, from the dialing side, by default *(open point: two-way if the owner
    prefers)*.
  - A unit is sent through the stellarator by an explicit order (a "go through" target on the
    stellarator). The pathfinder does not plan routes through stellarators in this task.
- **Saved and deterministic.** Links, timers and placements are state, hashed and saved.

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
