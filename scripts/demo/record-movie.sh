#!/bin/bash
# Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
# Records the masters of the gameplay movies (task 198): two game instances, each seat played by
# the game's computer player, the setup shown by a launcher tour, each window captured alone
# (no desktop bar) at full size into its own master file (the launcher and lobby only; the game records itself). Instance 1 is the
# organiser (it hosts) and plays aloud; instance 2 is the guest (it joins) and is silent; each
# process records the sound it makes to its own WAV (audio/), so the speakers are not captured.
# start.json holds the shared wall-clock start; each game writes an event log (eventsN.jsonl) and
# its narration (eventsN.narration.jsonl). scripts/demo/edit-movie.py cuts the two movies.
#
#   scripts/demo/record-movie.sh            the masters of the full movies (about 55 minutes)
#   TRIAL=1 scripts/demo/record-movie.sh    a three-minute trial
#   MOVIE=space scripts/demo/record-movie.sh   part two (task 240): the space ages and ascended
#                                           play, from the Spacefaring Age (the host tour
#                                           host-space), 35 minutes; the first to ascend takes
#                                           the evil path, the second the good (SIDE1/SIDE2
#                                           force a path); TRIAL=1 for the trial
#
# Read docs/demo-movie.md first. No input is simulated and no window is moved or closed: the
# instances open on their monitors by themselves (ROM_WINDOW_AT), the windows are found with
# the read-only xwininfo, and at the end the processes this script started are ended by PID.
# The game's own frames are recorded by the game (--record-video); only the launcher and the
# lobby are captured from their windows, by window id, and the capture stops if a window leaves
# its allowed area or changes its geometry.
# Settings (environment): BIN, OUT, DURATION, FPS, CRF, PRESET, AUTOPILOT, WIN (WxH of every
# window), AT1 and AT2 (the monitors' origins), DISPLAY.
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
BIN="${BIN:-$ROOT/app/target/release/rise-of-man}"
DATE="${DATE:-$(date +%Y-%m-%d_%H%M%S)}"
OUT="${OUT:-$HOME/Videos/ascension-movie/$DATE}"
MOVIE="${MOVIE:-ground}"
if [ "$MOVIE" = space ]; then
    # Part two (task 240, docs/demo-movie.md): the start age, the seed and the map are settled
    # by the host tour, the paths by these defaults.
    HOST_TOUR="${HOST_TOUR:-host-space}"
    # The trial runs the game at 1500 % to reach the ascension in its five minutes.
    [ "${TRIAL:-0}" = 1 ] && HOST_TOUR="${HOST_TOUR_TRIAL:-host-space-trial}"
    # The brains choose their paths (evil while a material enemy is left, else good): in the
    # proof the organiser ascends first and is evil, the guest ascends after it and is good.
    # SIDE1 and SIDE2 (good or evil) force a seat's path.
    SIDE1="${SIDE1:-}"
    SIDE2="${SIDE2:-}"
    SPACE_DURATION=2700
else
    HOST_TOUR="${HOST_TOUR:-host}"
    SIDE1="${SIDE1:-}"
    SIDE2="${SIDE2:-}"
fi
JOIN_TOUR="${JOIN_TOUR:-join}"
SIDE1_ARG="${SIDE1:+--autopilot-side $SIDE1}"
SIDE2_ARG="${SIDE2:+--autopilot-side $SIDE2}"
# Both seats keep their cities far apart (task 245); CITY_SPACING= (empty) switches it off.
CITY_SPACING="${CITY_SPACING-80000}"
SPACING_ARG="${CITY_SPACING:+--autopilot-city-spacing $CITY_SPACING --autopilot-city-spacing-strict}"
if [ "${TRIAL:-0}" = 1 ]; then
    DURATION="${DURATION:-$([ "$MOVIE" = space ] && echo 330 || echo 200)}"
    # the camera director's first zoom out comes early, to be seen in the trial (210 s otherwise)
    export ROM_DIRECTOR_ZOOM_SECONDS="${ROM_DIRECTOR_ZOOM_SECONDS:-100}"
else
    DURATION="${DURATION:-${SPACE_DURATION:-3300}}"
fi
FPS="${FPS:-30}"
CRF="${CRF:-18}"
PRESET="${PRESET:-superfast}"
AUTOPILOT="${AUTOPILOT:-balanced:easiest}"
# The organiser plays balanced, the guest builds; with the host tour seed 5 and both on one planet
# they meet from about tick 42 000 and neither is defeated in 198 000 ticks (docs/demo-movie.md).
if [ "$MOVIE" = space ]; then
    # Part two (docs/demo-movie.md): the easiest brains never ascend; these two do, the first at
    # about tick 33 400 and the second 5 400 ticks later, and the good wins at about 111 000.
    AUTOPILOT1="${AUTOPILOT1:-balanced:toughest}"   # the organiser (instance 1)
    AUTOPILOT2="${AUTOPILOT2:-balanced:moderate}"   # the guest (instance 2)
else
    AUTOPILOT1="${AUTOPILOT1:-balanced:easiest}"    # the organiser (instance 1)
    AUTOPILOT2="${AUTOPILOT2:-builder:easiest}"     # the guest (instance 2)
fi
# The windows are asked to open at a monitor's origin (ROM_WINDOW_AT), but GNOME's window manager
# places them itself (on the primary monitor, maximised when large): the position is not ours. The
# capture therefore finds each instance's windows by process, and checks every one against the
# desktop's work area (x 0 to 1882, and on each monitor under its bar) and stops when a window
# lies outside it or changes its geometry.
WIN="${WIN:-1778x1000}"
AT1="${AT1:-0,0}"
AT2="${AT2:-0,1120}"
RIGHT="${RIGHT:-1882}"
START_AFTER="${START_AFTER:-90}"
export DISPLAY="${DISPLAY:-:0}"

WIDTH="${WIN%x*}"
HEIGHT="${WIN#*x}"
WORK="$OUT/work"
mkdir -p "$OUT" "$OUT/masters" "$WORK/i1/config/rise-of-man" "$WORK/i2/config/rise-of-man" "$WORK/i1/data" "$WORK/i2/data"
rm -f "$WORK/keys"
LOG="$OUT/record.log"
exec > >(tee -a "$LOG") 2>&1

say() { echo "[$(date +%H:%M:%S)] $*"; }

for tool in ffmpeg xwininfo python3; do
    command -v "$tool" >/dev/null || { echo "missing: $tool"; exit 1; }
done
[ -x "$BIN" ] || { echo "no game binary at $BIN (cargo build --release -p rom-app)"; exit 1; }

# Disk: masters about 17 Mbit/s each (crf 18), sound 0.7 GB an hour per instance; the edit then
# writes about 6 Mbit/s a side. Refuse to start with less than 3 times the total free.
MASTER_GB_HOUR=15      # two masters
AUDIO_GB_HOUR=2        # two WAV pairs (launcher and game each) at 44.1 or 48 kHz
EXPECTED_MB=$(( (MASTER_GB_HOUR + AUDIO_GB_HOUR) * 1024 * DURATION / 3600 ))
FREE_MB=$(df -Pm "$OUT" | awk 'NR==2 {print $4}')
echo "expected masters and sound: about $(( (MASTER_GB_HOUR + AUDIO_GB_HOUR) )) GB an hour, $EXPECTED_MB MB for $DURATION s; free: $FREE_MB MB"
if [ "$FREE_MB" -lt $(( EXPECTED_MB * 3 )) ]; then
    echo "refusing to start: less than 3 times the expected size is free"
    exit 1
fi
mkdir -p "$OUT/audio" "$OUT/video"

PIDS=()
FEEDERS=()
ENCODERS=()
cleanup() {
    trap - EXIT INT TERM
    say "stopping"
    for pid in "${FEEDERS[@]:-}"; do [ -n "$pid" ] && kill "$pid" 2>/dev/null; done
    # The games: the launcher and the game process it started, by PID.
    for pid in "${PIDS[@]:-}"; do
        [ -n "$pid" ] || continue
        for child in $(pgrep -P "$pid" 2>/dev/null); do kill "$child" 2>/dev/null; done
        kill "$pid" 2>/dev/null
    done
    sleep 1
    for pid in "${ENCODERS[@]:-}"; do [ -n "$pid" ] && kill -INT "$pid" 2>/dev/null; done
    for pid in "${ENCODERS[@]:-}"; do [ -n "$pid" ] && wait "$pid" 2>/dev/null; done
    rm -f "$WORK/v1.raw" "$WORK/v2.raw"
    say "done: sizes: $(du -sh "$OUT/masters" "$OUT/audio" 2>/dev/null | tr '\n' ' ')"
}
trap cleanup EXIT INT TERM

# ---- the masters: one encoder for each instance's raw stream; instance 1 takes the sound ----
FIFO1="$WORK/v1.raw"; FIFO2="$WORK/v2.raw"
rm -f "$FIFO1" "$FIFO2"; mkfifo "$FIFO1" "$FIFO2"
master() { # n fifo, then extra inputs and maps from the environment of the call
    ffmpeg -y -hide_banner -loglevel warning -stats \
        -thread_queue_size 32 -use_wallclock_as_timestamps 1 -f rawvideo -pixel_format yuv420p \
            -video_size "${WIDTH}x${HEIGHT}" -framerate "$FPS" -i "$2" \
        -map 0:v -c:v libx264 -preset "$PRESET" -crf "$CRF" -pix_fmt yuv420p -g $((FPS * 2)) \
        "$OUT/masters/instance$1.mkv" 2>"$OUT/ffmpeg-master$1.log"
}
T0="$(date +%s.%N)"
printf '{"t0": %s, "fps": %s, "size": "%s", "autopilot": "%s,%s", "movie": "%s", "sides": "%s,%s", "organiser": 1, "guest": 2}\n' "$T0" "$FPS" "$WIN" "$AUTOPILOT1" "$AUTOPILOT2" "$MOVIE" "$SIDE1" "$SIDE2" >"$OUT/start.json"
master 1 "$FIFO1" & ENCODERS=($!)
master 2 "$FIFO2" & ENCODERS+=($!)

# ---- a feeder: the current window of one instance as raw frames, black when there is none ----
ffmpeg -y -loglevel error -f lavfi -i "color=black:s=${WIDTH}x${HEIGHT}" -frames:v 1 \
    -pix_fmt yuv420p -f rawvideo "$WORK/black.raw"
# The processes of an instance: its launcher and the game the launcher started, by PID.
instance_pids() { echo "$1 $(pgrep -P "$1" 2>/dev/null | tr '\n' ' ')"; }

feed() { # name pid fifo top bottom: the monitor band the instance's windows must lie in
    local name="$1" pid="$2" fifo="$3" top="$4" bottom="$5"
    local current="" geometry="" seen="" waiting="" writer="" stopped=0 kind id w h x y
    exec 3>"$fifo"
    while true; do
        if [ "$stopped" = 0 ]; then
            read -r kind id w h x y < <(python3 -I "$HERE/find-window.py" "$RIGHT" "$top" "$bottom" "$top" "$bottom" $(instance_pids "$pid"))
        else
            kind=""
        fi
        if [ -n "$writer" ] && ! kill -0 "$writer" 2>/dev/null; then writer=""; current=""; fi
        if [ "$kind" = BAD ] && [ -z "$writer" ]; then
            # not captured yet (the window is still being placed): wait, do not capture
            [ "$waiting" != "$id $w" ] && echo "[$(date +%H:%M:%S)] $name: not capturing window $id yet: $w" >>"$OUT/windows.log"
            waiting="$id $w"
        elif [ "$kind" = BAD ] && [ "$id" != "$current" ]; then
            # another window (the lobby, still being placed) while one is captured: wait for it
            [ "$waiting" != "$id $w" ] && echo "[$(date +%H:%M:%S)] $name: not capturing window $id yet: $w" >>"$OUT/windows.log"
            waiting="$id $w"
        elif [ "$kind" = BAD ]; then
            echo "[$(date +%H:%M:%S)] $name: STOP: window $id $w" >>"$OUT/windows.log"
            kill "$writer" 2>/dev/null; wait "$writer" 2>/dev/null
            writer=""; stopped=1
        elif [ "$kind" = OK ]; then
            if [ "$id" = "$current" ] && [ "${w}x${h}+${x}+${y}" != "$geometry" ]; then
                echo "[$(date +%H:%M:%S)] $name: STOP: window $id changed from $geometry to ${w}x${h}+${x}+${y}" >>"$OUT/windows.log"
                [ -n "$writer" ] && kill "$writer" 2>/dev/null && wait "$writer" 2>/dev/null
                writer=""; stopped=1
            elif [ "$id" != "$current" ] && [ "$seen" != "$id ${w}x${h}+${x}+${y}" ]; then
                # a new window is captured only once its geometry has stood still for a poll
                seen="$id ${w}x${h}+${x}+${y}"
            elif [ "$id" != "$current" ]; then
                [ -n "$writer" ] && kill "$writer" 2>/dev/null && wait "$writer" 2>/dev/null
                echo "[$(date +%H:%M:%S)] $name: window $id ${w}x${h}+${x}+${y}" >>"$OUT/windows.log"
                ffmpeg -y -loglevel error -f x11grab -framerate "$FPS" -draw_mouse 0 -window_id "$id" -i "$DISPLAY" \
                    -vf "scale=${WIDTH}:${HEIGHT}:force_original_aspect_ratio=decrease,pad=${WIDTH}:${HEIGHT}:(ow-iw)/2:(oh-ih)/2:black,format=yuv420p" \
                    -fps_mode cfr -r "$FPS" -f rawvideo - >&3 &
                writer=$!
                current="$id"
                geometry="${w}x${h}+${x}+${y}"
            fi
        elif [ -n "$writer" ]; then
            kill "$writer" 2>/dev/null; wait "$writer" 2>/dev/null; writer=""; current=""
        fi
        if [ -z "$writer" ]; then
            for _ in $(seq $((FPS / 2))); do cat "$WORK/black.raw" >&3; done
        fi
        sleep 0.5
    done
}
# ---- the two instances ----
launch() { # n at tour extra...
    local n="$1" at="$2" tour="$3"; shift 3
    env -u WAYLAND_DISPLAY \
        XDG_CONFIG_HOME="$WORK/i$n/config" XDG_DATA_HOME="$WORK/i$n/data" \
        ROM_WINDOW_AT="$at" ROM_WINDOW_SIZE="$WIN" ROM_LAUNCHER_SIZE="$WIN" \
        ROM_LAUNCHER_TOUR="$HERE/tours/$tour.tour" ROM_TOUR_KEYS="$WORK/keys" \
        ROM_NET_READY=1 "$@" \
        "$BIN" >"$WORK/i$n.log" 2>&1 &
    PIDS+=($!)
    say "instance $n started (pid $!) at $at"
}
launch 1 "$AT1" "$HOST_TOUR" ROM_NET_KEYS="$WORK/keys" ROM_NET_START="$START_AFTER" \
    ROM_AUDIO_RECORD="$OUT/audio/launcher1.wav" \
    ROM_LAUNCHER_APPEND="--autopilot $AUTOPILOT1 $SIDE1_ARG $SPACING_ARG --sun fixed --size $WIN --bind 127.0.0.1 --event-log $OUT/events1.jsonl --record-video $OUT/video/game1.mkv --audio-record $OUT/audio/game1.wav"
launch 2 "$AT2" "$JOIN_TOUR" ROM_AUDIO_RECORD="$OUT/audio/launcher2.wav" ROM_AUDIO_SILENT=1 \
    ROM_LAUNCHER_APPEND="--autopilot $AUTOPILOT2 $SIDE2_ARG $SPACING_ARG --sun fixed --size $WIN --event-log $OUT/events2.jsonl --record-video $OUT/video/game2.mkv --audio-record $OUT/audio/game2.wav --audio-silent"

feed one "${PIDS[0]}" "$FIFO1" 0 1080 & FEEDERS+=($!)
feed two "${PIDS[1]}" "$FIFO2" 1112 2160 & FEEDERS+=($!)
say "recording $DURATION s into $OUT"
END=$((SECONDS + DURATION))
while [ "$SECONDS" -lt "$END" ]; do
    sleep 2
    for pid in "${PIDS[@]}"; do
        kill -0 "$pid" 2>/dev/null || { say "instance pid $pid has ended: stopping early"; END=0; }
    done
done
