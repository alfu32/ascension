# The gameplay movie (task 198)

Two game instances on two monitors, each seat played by the game's computer player (the
autopilot), the setup shown by a scripted launcher tour, each window recorded alone at full size
into a master, then an edit that cuts between the two players by what happens.

## The pieces

| Piece | Where | What it does |
| --- | --- | --- |
| Autopilot | `--autopilot <profile:difficulty>`, `rom-app/src/autopilot.rs` | a `rom_ai::Brain` plays this machine's own seat. Each tick, before the world steps, it thinks on the world this machine sees and its orders go through the person's own order sink: standalone the world takes them, in a network match they are sent to the server like clicks. Hosting (`--host`) carries it for the host's seat, `--connect` for a joiner's. No simulation change; no handicap is granted (that is a match setup matter). |
| Launcher tour | `ROM_LAUNCHER_TOUR=<file>`, `launcher/tour.rs`, `scripts/demo/tours/` | a script of launcher steps played visibly through the launcher's own state changes: `screen`, `highlight`, `set`, `scroll`, `wait`, `wait-file`, `start`. A highlighted control is ringed in cyan. A count steps to its value press by press. `set key @file` and `wait-file` take a file name with `${VARIABLE}` expanded. The host's tour configures and hosts the game and writes the first key (`ROM_NET_KEYS`); the guest's waits for that file and joins `http://127.0.0.1:7400/` with it. |
| Window placement | `ROM_WINDOW_AT=x,y`, `ROM_WINDOW_SIZE=WxH`, `placement.rs` | the launcher, lobby and match windows of an instance open at that point of the desktop (a monitor's origin); the game window's size is `--size`. |
| Event log | `--event-log <file>`, `event_log.rs` | one JSON line per notable moment with wall time and game time: `start`, `age`, `city`, `battle` (the first blow on this player after a game minute of calm, from the alerts), `liftoff`, `landing`, `aircraft`, `spacecraft`, `curfew`; and once a game second an `activity` line: hits dealt and taken, orders given, whether the camera's view changed, whether a construction, training or research is under way. Read-only on the world. |
| Narration | `narration.rs`, `<event log>.narration.jsonl` | the autopilot speaks in the first person about what its orders build, train and research and what happens to it, and what the player's state gives to say: a building finished, a batch of units, research done, a stock milestone, the people growing, an enemy in sight ("I'm going to build a granary: ...", "Oh no, I'm under attack!", "Quickly, let's train some archers!"). Moods: neutral, excited, alarmed, proud. Everything about a thing comes from the rules (names, the description the tooltips show, a unit's weapons, a technology's modifiers); the only words in code are templates, picked by a seeded generator. Pacing in wall time: a line every 6 to 8 s at most, at least 3 s of silence after one, a crowded lower priority dropped; a line is shown 70 ms a character, 2.5 to 6 s. Each line keeps its facts (`kind`, `item`, `count`, `reason`) so a later edit can word it in the third person. |
| HUD driver | `hud_driver.rs` (with `--autopilot`; `ROM_NO_HUD_DRIVER=1` turns it off) | the autopilot plays a construction, a training or a research like a person: it selects the builder or the building (a click on it), opens the palette's tab (and turns the page when the button is on another), presses the button (`PickEvent::HudClick`, the code a click runs; a construction shows its placement ghost and is placed with a click at the chosen site), one sequence at a time with 1 s pauses; the narration line goes with the selection. Any other order, a button that is not found and a sequence stuck for 25 s are given as the brain made them. The new-age splash is closed after 3.6 s (`SimLink::close_age_dialog`, the action of its button), and the camera director waits until it is closed. |
| Camera director | `camera_director.rs` (runs with `--autopilot`) | moves the player's camera through the render bridge's own calls (`focus_surface`, the bridge's wheel event for the zoom), smoothly (20 eased steps over 1.6 s), holds each shot 8 s at least and never moves while a narration line is on screen or before the narrator may speak again (so the line about the shot is said). Subjects, first new one wins: a battle the player is in (alerts), a new city, a lift-off, a ship or aircraft, the newest building under construction or at work, the army when three or more fighters are on the move; after 40 s with nothing new it returns to something of the player's. After an age advance and every 210 s (`ROM_DIRECTOR_ZOOM_SECONDS` shortens it; the trial uses 100) it zooms out and back. Each shot has its own eye distance, which the render thread glides to (`RenderBridge::set_zoom_target`, eased by frame time through the zoom camera): 18 tiles for a building (it fills about a third of the frame), 34 for an army, 30 for a battle or a city, 26 for a ship, 48 for the town. The zoom out reaches only what the age allows (about 50 tiles in the Ancient age, so it shows more in later ages). Each zoom is one eased move in one direction, made on the orbit camera by the render thread (it ends within 3 % of the target, is not started within 10 % of it, and nothing is corrected afterwards); the director asks for no other move meanwhile. As a shot arrives the camera turns about its subject once, 70 to 120 degrees, eased over 1.6 s and always the same way (`RenderBridge::set_turn_rate`, the camera's own rotate), to show the side not yet seen; the angle differs from the last two views; never when a narration line began less than a second ago. Shot distances are not closer than 26 tiles (a town block) and are scaled by the age band (x1 for ordinals 0 to 3, x1.7 for 4 to 8, x2.6 later); about every 75 s with nothing new it peeks: a pan a third of a screen wide toward the enemy once seen, else a resource field being worked, else the coast, else the territory's edge, two seconds out, two seconds there, two seconds back. Every zoom, rotate and pan start and end is a `zoom`, `rotate` or `pan` event in the activity log (`zoom` ends carry the reversals counted: 0), and `zoom_at` samples the distance every two game seconds. Both games start with the sun fixed (`--sun fixed`) so the frames are in daylight. Every move is a `camera` event and marks the second's `moved` in the activity log. |
| Sound | `--audio-record <file.wav>`, `--audio-silent`; for the launcher `ROM_AUDIO_RECORD`, `ROM_AUDIO_SILENT` (`rom-audio` `Recording`) | each process writes its final mix (16-bit stereo, the device's rate) to a WAV whose header stays true as it grows, with `<file>.wav.json` holding the wall-clock start. `--audio-silent` keeps the speakers quiet while recording (the guest). No speakers are captured and no mixer is touched. |
| Recording | `scripts/demo/record-movie.sh` | starts both instances, finds each one's current window with read-only `xwininfo` (`find-window.py`: the match window, else the lobby, else the launcher, on the instance's monitor), captures only that window with `ffmpeg -f x11grab -window_id` (so no desktop bar), and encodes one master per instance (x264 superfast crf 18, Matroska, picture only). `start.json` holds the shared start. It prints the expected size an hour first and refuses to start when the free space is below 3 times the expected total. |
| Edit | `scripts/demo/edit-movie.py` | builds the two movies from the masters, the WAVs and the logs. |

## Encounters without destruction

Both sides start together on one planet (`placement` Together in the host tour, Cluster map, seed 5),
the organiser's autopilot is `balanced:easiest` and the guest's `builder:easiest` (`AUTOPILOT1`,
`AUTOPILOT2`). `rom ai-match --universe --style map.many_worlds --start-placement together
--research-speed 500 --ticks 198000` (the flag is new) over three seeds: seed 5 12/12 cities, first
contact at tick 105 901; seed 6 11/11 cities, first contact at 42 421; seed 7 9/11 cities, no contact;
all Playing, nobody defeated. Seed 5 was chosen after seeds 11 to 16 were run at the same settings (11 and 12 ruined one side, 16 hurt one, 13 to 15 met late or never) and a start frame of both sides was looked at: both on open grass land of one planet with trees at hand. Balanced against balanced was crushing in seed 6 (one side ended with 10
buildings and 5 units), and builder against builder let one side be defeated in seed 6 (tick 80 000), so
the mixed pair and the fixed seed are the setting; no data value or code was changed.

## Windows

`ROM_WINDOW_AT` and `ROM_WINDOW_SIZE` are asked of the window manager, which GPUI's X11 backend cannot
tell where a window goes (its display is the whole desktop) and which maximises large windows onto
a monitor of its own choice. So each window, once it exists, is looked up by its process id and title
(`placement::settle`, read-only X queries) and, as a toolkit does for its own window, restored,
moved to the monitor of `ROM_WINDOW_AT` and maximised again with EWMH `_NET_WM_STATE` requests, until
it stands there for two looks. Launcher and lobby draw their own frame while `ROM_WINDOW_AT` is set.
Instance 1 ends maximised on HDMI-2, instance 2 on eDP-1 below GNOME's bar. The recorder captures a
launcher or lobby window only once it is maximised, wholly inside its instance's monitor and steady,
and stops that capture if its geometry changes. The host listens on 127.0.0.1 (`--bind`), so the
lobby shows that address and no machine name.

## The two movies

The organiser (instance 1: the Host a game tour, the lobby, its play, its own sound) and the guest
(instance 2: the Join a game tour, the lobby, its play, its own sound) each make a full movie, cut
into parts of at most 14:50, 1920x1080 (the 1882-wide window padded centred on black), the black
before the launcher's first frame trimmed, each part's sound normalised to -16 LUFS (two-pass `loudnorm`).
Per part: `part-NN.mp4` (x264 medium crf 20, AAC 192 kbps), `part-NN.srt` and `part-NN.vtt` (the same captions, SubRip and WebVTT)
and `part-NN-voice.tsv` (start, end, subject, mood, text; one speaker). Subtitles are not burned in.
`edit-movie.py <run> --dry-run` prints the parts and the lines. `--pip` is the mixed movie for later:
the main player full frame with the other in an inset, cutting between them at lulls; it is as it
was begun and its subtitles are still each side's first-person lines.

## Running it

```sh
cd app && cargo build --release -p rom-app
TRIAL=1 scripts/demo/record-movie.sh                 # about two minutes of masters
scripts/demo/edit-movie.py ~/Videos/ascension-movie/<date> --dry-run
scripts/demo/edit-movie.py ~/Videos/ascension-movie/<date> --segment 40   # the trial's short parts
scripts/demo/record-movie.sh                         # the full movie, about 55 minutes
scripts/demo/edit-movie.py ~/Videos/ascension-movie/<date>
```

Instance 1 (the host) goes on HDMI-2 at `0,0`, instance 2 (the joiner) on eDP-1 at `0,1080`
(`AT1`, `AT2`). The two instances use separate settings and data folders under `<run>/work/`;
instance 2 is muted through its own sound settings. The sound is the default output's monitor
source, read only; anything else playing on the computer is in it too.

## What the movies show, and what they do not

The camera is not moved by the autopilot: each window shows its player's home city and view until
a person moves the camera, so the picture shows the town, the HUD and what the HUD says. The
setup is a tour of the Host or Join form, then the lobby (both players ready), then the match.

## Frame rate on a busy computer

The game's own recording stamps frames with the time they arrive (`-use_wallclock_as_timestamps`) and
fills gaps by repeating frames, so a recording is as long as the time it covers. The first full take
(before this was done) lost about 18 % of its time to a loaded computer (a video of 44 minutes for 54);
the edit stretches such a recording to the time it covers, so the picture keeps step with the sound and
the logs on average, though not frame for frame where the drops were. Record with nothing else heavy
running.

## Part two: the space ages and the ascension (task 240)

The second movie continues the story from the Spacefaring Age (age 11 on the HUD, ordinal 10): the
space ages, the Galactic Federation, the ascension and ascended play. Same two instances, the same
recorder and edit; what is new:

| Piece | What it does |
| --- | --- |
| Later start | `scripts/demo/tours/host-space.tour` is the host tour with `highlight age`, `set age 10` (the setup's start-age window; the tour's `highlight` now rings the age field too and `set age` shows the choice in its dropdown). `MOVIE=space scripts/demo/record-movie.sh` uses it with the guest's ordinary `join` tour. |
| Paths | `--autopilot-side good\|evil` (`autopilot.rs`): the brain's own `ascend_good` or `ascend_evil` order is made the order of that side (the avatar stays the brain's choice); no simulation change. Without it the brain chooses: evil while a material enemy is left, good when none is (task 236). The recorder takes `SIDE1`, `SIDE2` for the two seats. |
| Spacing and pacing (task 245) | `--autopilot-city-spacing <milli-tiles>` and `--autopilot-city-spacing-strict` set the brain's city spacing (task 241); the recorder passes 80000 and strict to both seats (`CITY_SPACING=` empty switches it off). The camera director lets a sequence finish: only a battle, an ascension or a power cuts in after three seconds; calm shots last 4.5 to 7 s, action 2.5 to 4.5 (mean about 5 over a trial). |
| Movie options (task 248) | `--autopilot-garrison-outside`, `--autopilot-walls`, `--autopilot-air-patrol`, `--autopilot-sea-patrol` turn on the brain's options of the same names (`docs/computer-player.md`, task 248): soldiers' buildings round a fort outside the cities, a ring of walls with gates and towers round the capital, aircraft and warships on patrol near it. `--no-camera-director` leaves the camera to the script's `cam` lines even with an autopilot (the ages clips of task 248 turn steadily about the capital). |
| Event log | new kinds: `starship` (a spacecraft of the player's has left the ground or is in a star's plane), `jump` (a ship sets out along a route), `colony` (a city on a body where the player had none), `claim` (a resource world kept by the player's ship), `ascend` (the ascension, then the path chosen), `avatar` (the avatar's arrival, and a fight in which an avatar strikes or is struck), `power` (a counter of the path advances: `terraform`, `create_body`, `create_star`, `destroy_city`, `destroy_planet`, `destroy_system`), `stellarator` (`placed`, `dialed`, `travelled`). Read-only on the world (`space_watch.rs`). |
| Narration | first person, templates over names from the rules and the world: the path chosen ("I choose the good path: I heal worlds, make new ones, then light stars." or the evil's), and each power with its count toward the win it serves ("I light a new star! 3 of 5 wins the match."). |
| Camera director | the moments above are shots (a position in a star's plane is the star-system view the camera flies to, another planet is flown to and the shot follows when its globe is the view); the avatar and the fleet are shots of their own; the zoom out, from the Fusion age, takes turns between the star system (eye distance 36 000 tiles) and the star map (the farthest the age allows); a battle on any body counts. |
| Power stage | `power_stage.rs`: the brain's power orders (bring life, create a body or a star, destroy a city, a planet or a star system, place a stellarator) are held while the director goes to their target; the order is given after the camera has stayed there 2.5 s and the shot stays six seconds after it (the target is shown before and after the power acts). An order is held 45 s at most; one of a kind at a time. The order itself is the brain's, through the ordinary sink. |
| Edit | `edit-movie.py <run> --title "Part two: the space ages and the ascension"` puts a four-second title card (the game's own font, `app/assets/fonts/DejaVuSans-Bold.ttf`, drawn by ffmpeg) before the first part of each movie, the first part's picture shorter by it so no part passes 14:50, its captions after it. The earlier run under `~/Videos/ascension-movie/movie-20261201-091840` is only read (`--dry-run`). |

### Headless proof

**Headless proof** (`rom ai-match`, seed 5, universe, `map.many_worlds`, players together,
`--start-age age.starfaring`, research speed 500, 200000 ticks, hash 048c4c7df435a565): the
`toughest` computer player (organiser) ascends on the evil path at tick 33419 and destroys a
city at 33427; the `moderate` one (guest) ascends on the good path at 38815, reaches terraform
level 10 and 5 created bodies at 63033, and creates stars at 63053, 75053, 87053, 99053 and
111053, the fifth winning the match; the evil descends at 45422. Powers used: ascend, destroy
city, terraform, bring life, create body, create star. The easiest difficulties never ascend, so
the recording uses `toughest` against `moderate`.

**Cinematography (owner, 2026-12-11).** The director cuts instead of travelling: shots last 3 to
7 s (2 to 4 in action), always with one steady move (push in, pull out, arc, pan, rise, descend),
never the same twice running; a subject is told in two to four shots of different sizes (wide,
medium, close, reaction) from different sides; a new moment cuts in after the shot on show has
lasted 3 s. Every shot is a `camera` event (`start`/`end size= move= secs= subject=`);
`scripts/demo/shot-list.py <events1.jsonl>` prints the shot list. `edit-movie.py` trims lulls
(6 s or more without a blow, order, narration or event; 2 s stay) with a short sound dip at each
join, and the subtitles follow. The render bridge gained `set_dolly_rate`, `set_pan_rate` and
`cut_to`.

### Running it

```sh
cd app && cargo build --release -p rom-app
TRIAL=1 MOVIE=space scripts/demo/record-movie.sh        # about 3 minutes, about 0.6 GB
scripts/demo/edit-movie.py ~/Videos/ascension-movie/<date> --dry-run --title "Part two: the space ages and the ascension"
MOVIE=space DURATION=2700 scripts/demo/record-movie.sh     # 45 minutes, about 12.8 GB
scripts/demo/edit-movie.py ~/Videos/ascension-movie/<date> --title "Part two: the space ages and the ascension"
```

The recording takes both monitors for its length; the owner starts it.


## The ages clips, second pass (task 248)

The store's ages clips (`~/Videos/ascension-movie/store-scenes-v2/`, `age-00-ancient` to
`age-14-federation`, each with its `.wav`) come from one continuous match, Ancient to Galactic
Federation: the same capital seen growing. Task 247 had shot ages 9 to 11 and 12 to 14 in two
further matches started in later ages, so its montage changed city at the Fusion cut.

- **Run.** `rise-of-man --script <rich start: grant-age age.ancient, research-all 1, 1 000 000 of
  each resource; 1 speed 400; 2 rankings; 3 hud assist-fold 0; 4 cam point 940,150; 5 cam turn
  3; 6 cam dolly 0.0025> --size 1920x1080 --no-chrome --universe --seed 4 --players 2
  --autopilot balanced:toughest --ai turtle:easiest --research-speed 200 --sun fixed
  --autopilot-city-spacing 120000 --autopilot-city-spacing-strict --autopilot-garrison-outside
  --autopilot-walls --autopilot-air-patrol --autopilot-sea-patrol --no-camera-director
  --event-log … --record-video … --audio-record … --audio-silent`, with `ROM_NO_HUD_DRIVER=1`,
  in the game's own window; about 290 s of wall time for all fifteen ages. Seed 4 puts the
  capital on a coast, so the sea patrol is in the frame; at research speed 200 each age lasts 12
  to 25 s.
- **Cut.** One clip per age from 0.5 s before the age's `age` event to 14 s after it, or 0.3 s
  before the next. The camera turns at a steady 3° a second about the capital and dollies out
  slowly as the town grows, with no zoom cycle; the age panel closes by itself.
- **Extra clips.** `extra-walls-close` (the Freedom-age capital close up, the defensive line and
  its towers behind it, vehicles and a builder's crane at work; from a second run of the same
  match fast-forwarded to the Modern age and zoomed in), `extra-aircraft-over-city` (the air
  patrol over the Freedom-age capital) and `extra-ships-at-sea` (destroyers patrolling off the
  Automation-age capital).
- **The camera's stagger** in the 247 montage was the edit, not the game: each match started its
  `cam turn` from the same heading, so where the montage joined clips of different matches
  (Automation to Fusion, Expansion to Abundance) the view jumped back. Measured frame to frame in
  the continuous recording, the turn keeps one direction through every age panel.
