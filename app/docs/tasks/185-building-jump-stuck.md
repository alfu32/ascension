# Task 185: A lifted building charging a jump never departs

The owner, 2026-11-29 (chat, with a screenshot, verbatim): "lisfted off building travel in inner
sollar system space, but do not finalise jump to other systems ....".

## What the owner sees (0.163.0)

- A lifted Citadel in the plane of the home system (Tau Draconis) is bound for the orbit of
  Epsilon Draconis II. The selection panel reads: "Charging jump to Epsilon Draconis: 1 s" and
  "Bound for the orbit of Epsilon Draconis II".
- It never jumps. Flying within the home system works.
- The match is in the Galactic Federation age, against one computer player.

## Material

- The owner's autosave from the moment, copied (do not use the owner's own folder):
  `/tmp/claude-1000/-home-alfu64-Development-rise-of-man/27c2b360-87db-40cf-bec9-ba7d69bfbe7f/scratchpad/t185/owner-autosave-3.rom`
- The owner's screenshot: `…/scratchpad/t185/owner-screenshot.png`.
- The code is in `crates/rom-sim/src/airlift.rs` (task 170b, the lift-off of buildings through
  the system and to other stars):
  - `charge_building` adds a tick to `stage_ticks`;
  - `building_jump_charge` reports `progress = min(stage_ticks, required)`, with `required`
    from `jump_charge_ticks`;
  - `depart_buildings` departs when `progress >= required`.
- Tests are in `airlift_space_tests.rs`. Ships use the same jump rules (`jumps.rs`).

## What to do

1. **Reproduce.** Load the autosave headless (rom-cli `replay`, or a test that loads a save)
   and step it.
   - Watch the Citadel's flight: its stage, `stage_ticks`, `required`, `toward`, and whether
     `charge_building` and `depart_buildings` run for it each tick.
   - Find why the charge stops one second short, or why the departure does not follow.
   - Candidates:
     - `required` changes from tick to tick;
     - `stage_ticks` is reset;
     - the charge is not stepped for this building;
     - `building_jump_charge` returns `None` in `depart_buildings` (for example
       `travel_path(..).get(1)`, or a body or system lookup);
     - `begin_transit` refuses;
     - the HUD's "1 s" is a rounding of a charge that is actually stuck.
2. **Fix the cause** in the simulation, so the building departs, crosses and arrives as
   task 170b intended.
   - If the charge cannot complete for a real reason (an inhibitor, damage, no route), the
     building must stop charging and say why. It must never sit at "1 s" forever.
3. **Test.**
   - A scenario test that fails before the fix and passes after: the same situation
     (a building in a system plane bound for a body in another system, the late ages) departs
     within its charge time.
   - Run it twice to the same hash.
   - If it can be done without storing the owner's save in the repository, also check that
     the owner's autosave departs after the fix.

## Crates

`rom-sim` (`airlift.rs`, and `jumps.rs` only if the cause is there), its tests. `rom-app` only
if the panel text is wrong.

## Done when

- **The gate** from `app/` is green: fmt, clippy `-D warnings`, workspace tests.
- **Hashes:** the playthrough and ascension hashes are unchanged; neither lifts buildings.
- **The duel table** equals main's.
- **Report** the cause, the fix, and the owner's save checked headless (the Citadel's
  departure tick and arrival), as AGENTS.md says.
