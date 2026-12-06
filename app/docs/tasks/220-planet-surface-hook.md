# Task 220: A render-extension hook that hands an edition the loaded planet's surface

Owner, 2026-12-06 (chat, HD edition): the HD program (task HD-8 in the HD repository) computes
its weather and ground cover from one climate function whose fixed parts are baked once per
planet from its geography (elevation, land and sea, terrain kinds). The render extension
(`rom-render` `extension.rs`, task 199) does not see the planet's surface today: `FrameContext`,
`WorldInfo` and `BodyInView` give only the ground at the point looked at and a 5×5 biome sample.
The render thread already holds the loaded planet as `Arc<PlanetScene>` (`n`, `kinds`, `heights`,
`sea_level`; `worker.rs`, `globe.rs`), and `Globe::new(&PlanetScene)` is public.

`rom-render` only (plus `app/docs/hd-seams.md`). The community edition must be unchanged: the
default does nothing.

## Read first

- `AGENTS.md` (hard rules 6–8: scope, pinned versions, graphics threading),
  `app/docs/hd-seams.md` (the extension's hooks and how they are documented),
  `crates/rom-render/src/extension.rs` (the `RenderExtension` trait, its default methods and
  tests), `worker.rs` (`publish_planet`, `publish_repaint`, where the render thread takes a
  planet scene and meshes it), `globe.rs` (`PlanetScene`, `Globe`).

## Change

- New `RenderExtension` method, default empty, called on the render thread:
  `fn planet_surface(&mut self, body: u32, scene: &Arc<PlanetScene>)` (or the closest shape that
  fits the code; say which), each time the render thread takes up a planet scene: a newly
  published planet, and a repaint (task 77's painted planets) with the new scene. `body` is the
  universe body id of that planet (find where the render thread knows it; on a flat test map or
  when there is no universe, say what is passed, e.g. 0).
- Whatever an edition needs to read the surface is public: `PlanetScene`'s fields and the
  sea level, `Globe::new`, `ground_height`, `tile_of`, `kinds()`, `planet_radius` (most already
  are; export what is missing from the crate root, as the other extension types are).
- Document the hook in `app/docs/hd-seams.md` and in its doc comment (when it is called, on which
  thread, that it must return quickly and do heavy work elsewhere).

## Done when

- Gate green (`cargo fmt`, clippy `-D warnings`, `cargo test --workspace`). Playthrough hash and
  duel unchanged (presentation only).
- **Test:** a test extension records the calls: one for the published planet with its body id,
  one more after a repaint; the default implementation draws exactly as before (the existing
  extension tests still pass).

Issue #224 (owner in chat; HD-8).
