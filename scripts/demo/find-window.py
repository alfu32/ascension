# Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
"""Says which window of one game instance may be recorded now, by id only (never a screen region).

usage: find-window.py <x max> <band 1 min y> <band 1 max y> <band 2 min y> <band 2 max y> <pid>...

Reads `xwininfo -root -tree` and `xprop` (both read-only). Only the launcher and the lobby are
recorded this way (the game's own pixels are recorded by the game, `--record-video`). The window
is the client window (the one with a process id) of one of the given processes, the instance's
launcher and the game it started. It must lie wholly inside x 0 to <x max> and inside one of the
two y bands (the monitors under their bars). Prints

    OK <id> <width> <height> <x> <y>    the window lies inside the allowed area
    BAD <id> <reason>                   it does not (partly off the monitor, under the bar, ...)

and nothing when there is none, or while the match window is open (the launcher then stands
behind it, and the game records itself).
"""
import re
import subprocess
import sys

LINE = re.compile(
    r'^\s*(0x[0-9a-f]+) "([^"]*)".*?\s(\d+)x(\d+)\+(-?\d+)\+(-?\d+)\s+\+(-?\d+)\+(-?\d+)\s*$'
)


def rank(title):
    if title.startswith("Ascension — Rise of Man"):
        return 2 if "Lobby" in title else 3
    if title.startswith("Rise of Man · Launcher"):
        return 1
    return 0


def run(*command):
    return subprocess.run(command, capture_output=True, text=True, check=False).stdout


def pid_of(window_id):
    match = re.search(r"=\s*(\d+)", run("xprop", "-id", window_id, "_NET_WM_PID"))
    return int(match.group(1)) if match else None


def viewable(window_id):
    return "IsViewable" in run("xwininfo", "-id", window_id)


def main():
    right = int(sys.argv[1])
    bands = [(int(sys.argv[2]), int(sys.argv[3])), (int(sys.argv[4]), int(sys.argv[5]))]
    pids = {int(p) for p in sys.argv[6:]}
    found = []
    match_open = False
    for line in run("xwininfo", "-root", "-tree").splitlines():
        match = LINE.match(line)
        if not match:
            continue
        window_id, title, w, h, _, _, x, y = match.groups()
        score = rank(title)
        if not score or int(w) < 400 or pid_of(window_id) not in pids:
            continue
        if not viewable(window_id):
            continue
        if score == 3:
            match_open = True
        else:
            found.append((score, window_id, int(w), int(h), int(x), int(y)))
    if match_open or not found:
        return
    score, window_id, w, h, x, y = sorted(found, reverse=True)[0]
    inside = any(top <= y and y + h <= bottom for top, bottom in bands)
    state = run("xprop", "-id", window_id, "_NET_WM_STATE")
    if "MAXIMIZED_VERT" not in state or "MAXIMIZED_HORZ" not in state:
        # the game places its own windows (moves and maximises them): wait for the final state
        print("BAD", window_id, "not maximised yet: %dx%d+%d+%d" % (w, h, x, y))
    elif x < 0 or x + w > right or not inside:
        print("BAD", window_id, "outside the allowed area: %dx%d+%d+%d" % (w, h, x, y))
    else:
        print("OK", window_id, w, h, x, y)


main()
