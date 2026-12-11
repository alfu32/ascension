# Task 240: The gameplay movie, part two: the space ages and ascended play

Owner, chat 2026-12-10 (verbatim): "we need to extend the gameplay video further into space
faring ages and into ascension gameplays". Issue #240.

Task 198 (`app/docs/demo-movie.md`, `app/docs/tasks/198-gameplay-movie.md`) made the first movie:
two instances on two monitors, each seat played by the autopilot, the launcher tour, window-only
recording, the camera director, first-person narration, an edit into parts of 14:50. It ran
about 54 minutes from the Ancient age and ended as both players entered the Spacefaring Age
(age 11). Its notes name the gaps: no star-system view for space shots.

This task makes a second movie that continues the story: the space ages (11 to 14), the
ascension, and ascended play.

## Read first

`AGENTS.md`; `app/docs/demo-movie.md`; `app/docs/tasks/198-gameplay-movie.md`;
`app/docs/ascended-play.md`; `app/docs/world-model.md` (camera from surface to star map);
`scripts/demo/` (recorder, tours, edit); `app/crates/rom-app/src/{autopilot,camera_director,
narration,event_log,hud_driver}.rs` and `launcher/tour.rs`. Task 236 (computer players play the
ascended game) must be merged first: the autopilot is the `rom-ai` brain.

## What to build

1. **A later start.** The host tour starts the match in the Spacefaring Age (the setup's
   start-age window; add a `set start_age …` tour step if the tour cannot set it yet), with
   settings that reach the Galactic Federation, the ascension of at least one player and a
   good stretch of ascended play within about 45–60 real minutes. Prove it headless first
   (`rom ai-match` with the same start age, map, placement, research speed and seed; report
   the ticks of each age, the ascension and the ascended powers used) and pick the seed by
   that proof and a look at its start frames, as task 198 did.
2. **Which paths.** Default: the organiser's autopilot ascends to the good path, the guest's to
   the evil path, so the movie shows both. If the autopilot's own choice (task 236: evil when
   facing defeat) would not give that, add an autopilot option (`--autopilot-side good|evil`,
   a choice the autopilot makes through the ordinary `ascend_good`/`ascend_evil` order; no
   simulation change). The recording ends at an ascended win or the planned length, whichever
   comes first. (The owner is asked on issue #240 whether one good and one evil is right; build
   it configurable.)
3. **Space shots for the camera director.** Subjects in the space ages: a starship launched,
   a fleet moving, a charged jump, a colony founded, a resource world claimed, an orbital
   battle, the star-system view (zoomed out to the system when the subject is in space) and,
   now and then, the star map. Ascended play: the avatar on the ascended planet, an avatar
   fight, each power used (terraform, a body created, a star created; a city, a planet, a
   star system destroyed: hold on the target before and after), a stellarator placed, dialed
   and a link travelled. Same director rules as before (smooth, held shots, narration first,
   no zoom reversals); the zoom out reaches the system and the star map only where the age
   allows it.
4. **Event log and narration** for those moments (new kinds: `starship`, `jump`, `colony`,
   `claim`, `ascend`, `avatar`, `power`, `stellarator`), first person as before, all words
   from the rules and templates; the narration says which path the player chose and why it
   matters.
5. **The edit**: two movies again (organiser, guest), parts of 14:50, each opening with a
   title card "Part two: the space ages and the ascension" drawn by `edit-movie.py` (ffmpeg
   drawtext with the game's font), subtitles as .srt/.vtt as before. The earlier movie's
   recordings stay untouched.

## Crates and files

`rom-app` (director, narration, event log, autopilot option, tour step), `scripts/demo/`,
`docs/demo-movie.md`. No `rom-sim` or `rom-ai` change (if the brain needs a hook, stop and
report).

## The recording waits for the owner

The trial (about 3 minutes, `TRIAL=1`) and the full recording use the owner's two monitors and
take the desktop for their length. Tell the orchestrator before either; the orchestrator asks the
owner. Window-only capture as before; never the desktop or its bars; no xdotool or wmctrl.

## Done when

Gate green from `app/` (fmt, clippy `-D warnings`, workspace tests), playthrough and ascension
hashes unchanged, the headless proof reported, the trial's stills looked at (space shot,
ascended planet, a power used), and the full recording left for the owner's go.

## Cinematography (owner, chat 2026-12-11)

Verbatim: "one complaint is that the scene cuts are too long .... camera is static for a very
long time without articulating a visual communication, there's no film plasticity, no
cinematography .... we need to be more dynamic, nothing fancy .... but it has to be a movie, it
has to be articulated ..."

The first movie's director held each shot at least 8 s, glided 1.6 s between subjects and waited
for narration, so the picture stood still for long stretches. The director becomes a simple film
grammar:

1. **Short shots.** A shot lasts 3 to 7 s (about 5 on average); never more than 10 s on one
   framing. Action (battle, destruction, a launch) cuts faster: 2 to 4 s.
2. **The camera always moves within a shot.** Each shot has one slow, steady move chosen from a
   small set: push in, pull out, arc (orbit) left or right, pan, rise or descend (crane). Never a
   still frame; never two consecutive shots with the same move.
3. **Cuts, not travels, between subjects.** A new subject is reached by a cut (the camera placed
   at once), not a long glide across the map. Glides only within a sequence on one subject.
4. **Sequences in shot sizes.** A subject is told in 2 to 4 shots: wide (establish where), medium
   (what), close (detail), possibly a reaction (the enemy, the target, the city). Never two
   consecutive shots of the same size and angle; vary the height and the side (the 30-degree
   rule).
5. **Show what is said.** The narration line's subject is on screen when it is spoken; the
   camera does not wait for silence to cut.
6. **No dead air.** With nothing new, the director makes a short tour of the player's own things
   (the city from the air, workers at a field, a factory at work, the fleet in orbit) in the same
   grammar, instead of holding.
7. **The edit tightens.** `edit-movie.py` trims lulls: seconds with no activity, no narration and
   no camera interest are cut (with a short sound crossfade), so the movie keeps a pace; the
   subtitles follow the trims.
8. **Nothing fancy:** no effects, transitions or titles beyond the part's opening card; plain cuts.

Prove it in the director's tests (shot lengths, move variety, no same-size repeats) and with the
trial's stills and a shot list from the event log (`camera` events: start, end, size, move).
