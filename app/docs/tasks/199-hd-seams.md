# Task 199: Hooks for the HD program, with the community edition unchanged

The owner, 2026-12-04 (verbatim): "we need to start developing the alternative HD version models
-> better meshing and textures, better effects, seeing bullets as tracers … laser rays rendered
with more plasticity … environment more realistic with weather, fog, and utimately the
possibility for the player to take any of the units and play them as if they would play an FPS
( planes and spaceships included ). better and more realistic sound effects … I dont want the
free version ( lets call it community version ... ) to be impacted."

Decisions (owner, 2026-12-04):
- **Repository:** the HD edition lives in the private repository `alfu32/ascension-hd`.
- **Program:** it is a separate HD program, built there on top of this repository's crates
  (pinned to a release tag). The community download stays exactly as it is, and both play
  together in one match.
- **Direct control:** taking direct control of a unit is gameplay and free in every edition
  (task 200).
- See `app/docs/editions.md`.

## What this task does

It gives the HD program a way in, and changes nothing that a community player sees, hears or
measures. No HD content, effect or model is written here: that work is in the private
repository and never enters this one (CLAUDE.md).

1. **`rom-app` becomes a library with a thin program.**
   - `rom_app::run(edition: Edition) -> anyhow::Result<()>` starts everything the program starts
     today.
   - `main.rs` becomes `rom_app::run(Edition::community())`.
   - `Edition` carries:
     - a name: "Ascension" for the community, a different one for HD, shown in the window title
       and in the launcher's About and version line;
     - the render extension (2);
     - the sound overrides (3).
   - Everything else (launcher, setup, network, saves, rules) is shared.
2. **`rom-render`: one extension point, called on the render thread.**
   - A trait (name it, for example `RenderExtension`) with default methods that do what the
     renderer does today.
   - It is created on the render thread, through a factory the edition passes in (AGENTS.md hard
     rule 8: every raylib object lives on the render thread).
   - Hooks, each with a default that draws exactly what is drawn now:
     - **shots:** draw what weapons throw, given the `ShotView`s and the flight state
       `projectiles.rs` keeps (position, direction, speed, age, weapon look);
     - **atmosphere:** before and after the world passes, with a frame context: the camera, the
       sun's light, render time, match tick, and the biome and height of the ground in view. It
       is for fog, weather and clouds; the default draws nothing;
     - **post-process:** the finished world image before the HUD is drawn over it; the default
       does nothing;
     - **models and materials:** given a model's key and part kit spec, an optional replacement
       mesh or material; the default is none;
     - **shaders:** an optional replacement source for a named shader; the default is none.
   - Keep the trait small, and design its exact API in this task. Write it down in a new
     `app/docs/hd-seams.md`: each hook, when it runs, what it receives, and what it must not do
     (touch the simulation, allocate per frame without bound, block).
   - **Presentation only.** Nothing in a hook reaches the simulation or its hash.
3. **`rom-audio`: replaceable sounds.**
   - The edition may give recorded sounds under the same names the game plays today
     (`unit.knight.fight.1` and so on). Each one replaces the generated sound of that name;
     names it does not give keep the generated sound.
   - An optional mixer stage (for example reverb by surroundings) with a pass-through default.
4. **Rename the cargo feature `hd` to `assist`.**
   - It carries only the computer-assisted affairs (task 193), free for everyone, and the name
     "HD" now belongs to the graphics edition.
   - Keep `default = ["assist"]`.
   - Update `app/docs/editions.md` and every mention in code, CI and scripts.

## Proof that the community edition is unchanged

- **Pictures.** Before changing anything, on main, take reference screenshots through the
  game's `--script` path with the release build: a planet with a battle in view (bullets, a beam
  and a rocket in flight), a city by day, and space. Retake them after the change: they must be
  identical to the pixel (same machine, same seed, same script). Report the comparison.
- **Sound.** Every sound in the community bank decodes to the same samples as before.
- **Speed.** `--bench` frame times before and after stay within run-to-run noise. Report both.
- **Hashes.** The playthrough `18de088ac92ec4b0`, the ascension `d75f72f81ad7b944` and the duel
  table (moderate–easiest 19–0, 1 draw, mean tick 48775) are unchanged.
- **The hooks work.** A test-only extension (under `tests/` or `examples/`, never shipped)
  proves that each hook is called: for example it tints the shots, draws one fog quad and
  replaces one model. Take a screenshot of it, open it with Read, and keep it out of the
  repository's images.

## Where

- `rom-app`: lib and program split, `Edition`, the feature rename.
- `rom-render`: the extension trait and its call sites.
- `rom-audio`: sound overrides and the mixer stage.
- Docs: `app/docs/hd-seams.md` (new), `app/docs/editions.md`.

This card touches three crates, which is allowed for this task only: the hooks have to meet at
the edition.

## Read first

- `AGENTS.md`, `CLAUDE.md`, `app/docs/editions.md`.
- `research/02-rendering-ui-stack.md` (render thread, mailbox).
- `crates/rom-render/src/lib.rs`, `worker.rs`, `projectiles.rs`, `scene.rs`, `scene/`,
  `materials.rs`, `sky.rs`, `sun.rs`.
- `crates/rom-audio/src/lib.rs`, `decode.rs`, `mixer.rs`, `engine.rs`, `table.rs`.
- `crates/rom-app/src/main.rs`, `Cargo.toml`, and the sound wiring in `sound.rs` and `sound/`.

## Not here

- Any HD effect, model, texture or recorded sound.
- Direct control of units (task 200).
- The private repository's own program (HD-1 there).

## Done when

- The gate is green.
- The pictures, sound and speed checks above pass and are reported.
- `cargo run -p rom-app` behaves as before.
- `app/docs/hd-seams.md` describes the hooks well enough for an implementer in the private
  repository to use them without reading the renderer.
