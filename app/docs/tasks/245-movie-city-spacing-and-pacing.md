# Task 245: The movie spreads its cities, and its shots hold longer

Follow-up of task 240 (issue #240) and task 241. Issue #245.

## Why

Task 241 gave the computer player an option that keeps its cities far apart (`Brain::set_city_spacing`,
`set_city_spacing_strict`; `rom ai-match --city-spacing 80000 --city-spacing-strict`), off by
default. The movie's autopilots do not use it yet, so its cities still crowd and their shields pile
up. And the camera director's shots are too short: the trial measured a mean of 3.1 s; the owner
wants a moving camera that cuts (`app/docs/tasks/240-movie-space-and-ascension.md`, section
"Cinematography"), about 5 s a shot on average (3–7 s, 2–4 s in action).

## Change (rom-app and scripts only)

1. `rom-app`: `--autopilot-city-spacing <milli-tiles>` and `--autopilot-city-spacing-strict`,
   parsed in `args.rs` beside `--autopilot-side`, passed to the autopilot as
   `Autopilot::with_city_spacing(Option<i64>, bool)` beside `with_side` (`autopilot.rs`), which sets
   the brain's options. Parser tests as for `--autopilot-side`.
2. `scripts/demo/record-movie.sh` and the movie's tours: both seats get
   `--autopilot-city-spacing 80000 --autopilot-city-spacing-strict` in both movies (override with
   `CITY_SPACING=` empty to switch it off).
3. The camera director (`camera_director.rs`): a shot on screen holds at least its minimum before a
   new event may cut in, and a wide→medium→close sequence finishes before the next starts, unless
   the event is a battle starting or an ascension. Aim for a mean of about 5 s; measure it with
   `scripts/demo/shot-list.py` on a trial-length run and report the distribution.
4. `scripts/demo/shot-list.py` gets its copyright header (`scripts/release/check_headers.py --fix`).

## Done when

- The release gate passes.
- `check_headers.py` is clean.
- A headless or windowed run of the space tour's first five minutes shows the following:
  - the cities are at least 80 tiles apart;
  - the shot mean is between 4.5 and 6 s, with no shot under 2 s outside action.
