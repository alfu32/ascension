# Task 231: Inner forest trees carry their leaves high; edge trees keep them low

Owner, chat 2026-12-09, with two pictures of forests (a ring of single trees; a forest whose
middle is one solid green body down to the ground): "forest bodies ... we should differentiate
between border trees and inner trees, the same as it happens in a real forest, the inner trees
don't have many leaves closer to the ground, most of their foliage is in the upper part."

`rom-render` (`features/trees.rs`, `features.rs`), and the seed rows `mesh.forest_centre` / `mesh.forest_edge` if the trees must be taller; presentation only.

## Read first

`AGENTS.md`; `app/crates/rom-render/src/features/trees.rs`: `forest_centre` (a tile inside a
forest: a low fill crown from 3 % of the height plus `count` crowns reaching beyond the tile)
and `forest_edge` (a tile at the forest's border: single trees with trunks and full crowns);
`features.rs` (how edge and centre tiles are split, test
`forest_edge_and_centre_tiles_are_split_correctly`); task 204 (tree fade in the instance
transform), task 228 (leaf state, `leaf_bits`, evergreen bit, fallen leaves on wood floors) and
task 229 (snow material) in `app/docs/climate-model.md`; `app/docs/hd-seams.md`.

## Change

1. **Inner trees (centre tiles):** tall trunks bare for most of their height; the foliage in
   the upper part (crowns starting at roughly half to two thirds of the tree's height, varied
   per tree), meeting their neighbours in a high, closed canopy. Replace the low fill that now
   starts at the ground with this; a sparse, low understorey (a few shrubs or saplings, dark)
   may stay so the floor is not empty, but no solid green body below the canopy. The forest
   floor shows between the trunks in shade (task 228's fallen leaves and the snow lie there).
   **Owner, chat 2026-12-09: "mind that the trees are so tall that the canopy is above a foot
   unit height."** The lowest leaves of an inner tree must be clearly above the tallest foot
   unit (citizens, infantry of every age, heroes): measure their drawn height
   (`entities::unit_height`, the model's `size[1]`) and keep the canopy's underside at least
   about 1.5 × the tallest of them, so foot units walk between the trunks under the canopy and
   are seen from a low camera. Today a forest tile is 1.35–1.45 tiles high (`mesh.forest_centre`,
   `mesh.forest_edge` in the seed); if half of that is not enough, make inner trees taller
   (a seed change to their `look` is allowed for this task) and say the numbers. Selection
   rings, health bars and markers of units under the canopy stay visible as they are today.
2. **Edge trees (edge tiles):** keep their crowns low and full, as a real forest's mantle, and
   fuller on the side facing open ground than on the side facing the forest.
3. **Conifers:** spruces inside a forest also lose their lower branches (a bare lower trunk,
   the green tiers up top); pines already carry a high crown. Edge spruces keep tiers to the
   ground.
4. **Every zoom:** from orbit and the home view the forest must still read as one closed
   canopy (the inner trunks are hidden under it); the change shows at street level and from a
   low camera at the forest's edge. Keep the far levels cheap; the close level may add trunks.
5. Everything that already works keeps working: autumn colours and bare twigs (228), snow on
   crowns and the floor (225, 229), the tree fade (204), the evergreen bit, shadows (a bare
   lower trunk casts a thin shadow; the canopy still shades the floor).

## Done when

Gate green; playthrough hash unchanged; before/after screenshots (game window only) at the same
spots: a street-level view inside a broadleaf forest, a low view of a forest's edge, a
conifer forest, and the home view (must look the same as before or better); a test that a
centre tile's crowns start high and an edge tile's start low; triangle counts per level before
and after; bench before/after (street and home view, alternated, two runs each).

Owner, chat 2026-12-09; issue #231. After task 230 (same crate).
