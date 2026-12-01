# Task 198: A gameplay movie: two instances, computer-played, recorded window by window

**As built (owner's later instructions, 2026-12-01):** two per-side movies (organiser: Host flow; guest:
Join flow), first-person subtitles as .srt and a voice line list (no burned-in subtitles), each
game's own sound, the game recorded from its own frames, launcher and lobby by window id only;
the autopilot drives the HUD (selection, tab and page, button); a camera director (framing,
minimum distance, age bands, purposeful rotation, peeks, no zoom reversals); the new-age splash
closed; daylight; seed 5, both on one planet. The side-by-side plan below was replaced. See
`docs/demo-movie.md`.

The owner, 2026-12-01 (chat, verbatim): "we need to make a 15min movie of gameplay, 2 instances,
one agent playing against another agent, make it fast, and mind that the agents do everything
possible in the game but not enough to destroy each other. lets first try with low cost agents.
the movie will have to be splt in slices of just under 15 minutes. mind that the resolution is
high enough ( maybe even maximise both windows ( if you need me to position them please say so,
i have 2 displays ). also dont neglect the setup part, so start with the launcher and
configuring a local game" — and: "mind that you capture only the window and not the os toolbar".

The owner's choices:
- the game's own computer players play both sides;
- both views side by side in one video;
- recorded on the desktop. The recording itself waits for the owner's go-ahead.

## The machine

- **Two monitors,** stacked:
  - HDMI-2: 1920×1080 at (0, 0);
  - eDP-1 (primary, GNOME's top bar): 1920×1080 at (0, 1080).
- **X11 via XWayland:** the game hides `WAYLAND_DISPLAY` itself (0.161.1).
- **ffmpeg 7.1** is installed.
- **Window capture** with `import -window <id>` works for release builds (tasks 186, 194).
- **No input simulation:** no xdotool, wmctrl or anything that moves, clicks or types into
  windows.

## What to build (the smallest that works)

1. **Autopilot for the local seat.** `--autopilot <profile:difficulty>` on the game:
   - the local player's seat is played by a `rom-ai` brain running on that machine;
   - it acts through ordinary orders (AGENTS.md hard rule 3), so in a network match the client
     sends them like clicks;
   - it is a thin wrapper: task 193 (computer-assisted affairs) will later build its toggles on
     it, so keep the hook clean.
   - **Hosting:** the launcher's hand-off and `--host` carry it for the host's own seat;
     `--connect` carries it for a joiner.
2. **"Not enough to destroy each other".**
   - Pick the difficulty and match options so that over the movie's length both players build,
     research, expand, reach the space ages, and skirmish with armies and fleets, but neither
     loses its capital or is defeated. For example: a difficulty with a long grace and small
     waves, and the pace options.
   - **Prove it headless first:** `rom ai-match`, or a two-seat duel with the same settings,
     for the planned length. Report the age reached and the losses.
   - **Data, not names:** no code branching on keys. If a cap is needed, it is a match option or
     an existing data value.
3. **"Make it fast".**
   - Game speed and the pace options, so the match moves through as many ages as a session of
     about 45–60 real minutes allows: 3–4 parts of just under 15 minutes.
   - Report the settings and the age reached at the end.
4. **The setup on screen: a launcher tour.** `ROM_LAUNCHER_TOUR=<file>`: a small script of
   launcher steps, played visibly with pauses:
   - open a screen (Host a game / Join a game);
   - set a field or choice (map, opponents 0, speed, pace, teams …);
   - highlight the control being changed, so the viewer sees it;
   - wait;
   - start.

   It goes through the launcher's own state changes, never input simulation. Show it:
   - **instance 1:** configuring and hosting a local game for two people;
   - **instance 2:** joining it. Find how instance 2 gets the address and key: for example, the
     host's address and first key written to a file the tour can read, or a LAN join that needs
     no typing. Say what you chose.
5. **Windows on their monitors.** `ROM_WINDOW_AT=x,y` (or arguments) places the launcher, lobby
   and game windows of an instance at a monitor's origin, as large as the monitor allows
   (1920×1080, or as GNOME permits; the game's `--size`). Instance 1 goes on HDMI-2, instance 2
   on eDP-1.
6. **The recording,** `scripts/demo/record-movie.sh`:
   - start both instances with their tours;
   - find each instance's current window by its title with read-only `xwininfo`;
   - capture **only that window** (`ffmpeg -f x11grab -window_id <id>`), following the launcher →
     lobby → game window changes;
   - compose the two side by side, 3840×1080 at 30 fps (`hstack`);
   - encode with x264, a quality that keeps the HUD text readable;
   - cut into parts of 14:50 (`-f segment`);
   - stop cleanly: the game through its own exit path or by ending the processes the script
     started.
   - **Output** goes to `~/Videos/ascension-movie/<date>/` (create it), not the repository.
   - **Check CPU:** two game instances plus encoding must not drop frames badly. If they do, use
     a faster preset or 1600×900 windows, and say so.
7. **A trial,** after telling the orchestrator, who asks the owner first: about 2 minutes, end to
   end (tours, lobby, game start, a minute of play, a cut into two short parts with a test
   segment time). Watch a few frames of it (extract stills with ffmpeg and open them with Read):
   - both views are there;
   - no GNOME bar is visible;
   - the HUD text is readable.

## Crates and files

`rom-app` (autopilot glue, the launcher tour, window placement), `rom-ai` (only if the brain
needs a small public hook), `scripts/demo/` (new), and the docs (`docs/launcher.md`, a short
`docs/demo-movie.md`). Task 196 is being merged; merge main first.

## Done when

- **The gate** from `app/` is green: fmt, clippy `-D warnings`, workspace tests.
- **Hashes:** playthrough and ascension unchanged.
- **The headless proof** of "no one destroyed" for the planned length, with the settings.
- **The trial recording** is done and its stills checked. Its location and size go in the
  report.
- **The full recording is not started.** The orchestrator runs it when the owner says go.
