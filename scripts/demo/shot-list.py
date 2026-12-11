#!/usr/bin/env python3
# Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
"""Prints the shot list of a recorded match from its event log (task 240).

usage: shot-list.py <eventsN.jsonl>

Each `camera` event of the director is `start|end size=… move=… secs=… subject=…`; one line is
printed per shot with its start in the log's own clock, the real length, size, move and subject,
then the number of shots, their mean length and the longest.
"""
import json
import sys


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    t0 = None
    open_shot, shots = None, []
    for line in open(sys.argv[1], encoding="utf-8"):
        try:
            e = json.loads(line)
        except ValueError:
            continue
        if e.get("kind") != "camera":
            continue
        word, _, rest = e.get("detail", "").partition(" ")
        fields = dict(f.split("=", 1) for f in rest.split() if "=" in f)
        t0 = e["wall"] if t0 is None else t0
        if word == "start":
            open_shot = (e["wall"] - t0, fields)
        elif word == "end" and open_shot:
            shots.append((open_shot[0], float(fields.get("secs", 0)), open_shot[1]))
            open_shot = None
    for start, secs, f in shots:
        print("%7.1f  %4.1f s  %-8s %-9s %s" % (start, secs, f.get("size"), f.get("move"),
                                                f.get("subject")))
    if shots:
        lengths = [s[1] for s in shots]
        print("%d shots, mean %.1f s, longest %.1f s" % (len(shots), sum(lengths) / len(lengths),
                                                       max(lengths)))


if __name__ == "__main__":
    main()
