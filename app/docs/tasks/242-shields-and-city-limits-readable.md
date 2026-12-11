# Task 242: Shields as one layer, city limits that read from afar

Owner, chat 2026-12-11 (task 241 has the verbatim message): with shields on, the overlapping
translucent domes pile up into a blue mist over the whole picture; the viewer cannot read the
city limits. Issue #242. Task 241 spreads the cities; this task fixes the drawing.

## Change (`rom-render`)

1. **Shields as one layer.** `overlay/shields.rs` builds each dome as translucent triangles;
   where domes (a city's and its forts', a neighbour's) overlap, and where a dome's far side shows
   through its near side, the blue adds up. Draw the domes so that every pixel gets the colour of
   at most one shield surface (the nearest): for example a depth-only pass of the domes, then the
   colour pass with the depth test equal, with back faces culled; or a stencil. Keep the rim on
   the ground, the shimmer and the hit flares (the flares may add on top).
2. **Lighter, clearer domes.** Mostly clear inside, brighter toward the edge (a fresnel rim), so
   what is under a dome reads at every zoom; the dome's brightness still tells how full its pool
   is. Check at the movie's distances (18 to 60 tiles) and from orbit.
3. **City limits that read.** Today the city area and the border are thin dashed lines
   (`app/docs/img/city-limits.png`), shown when …(find when). Make each city's area edge readable
   from the movie's distances: a solid, soft line or band on the ground in the owner's colour,
   thin at close range and still visible at 60 tiles, drawn for every city on screen (own, allied
   and enemy where seen), without hiding the ground. The border line may stay as it is.
4. HD hook: if the HD program draws shields through a hook, keep the hook's contract; say so.

## Done when

Gate green; the playthrough and ascension hashes unchanged (drawing only); pictures from the game
(own `--script`/`--screenshot`): two neighbouring shielded cities with forts, before and after,
at a movie distance and from higher up; a city's limit at 20 and at 60 tiles. Posted on issue
#242 for the owner's approval before merging. A bench of a shielded city: frame time before and
after.
