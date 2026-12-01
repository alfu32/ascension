# Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
"""Builds the gameplay movies from the masters and the logs (task 198).

usage: edit-movie.py <run folder> [--dry-run] [--segment 890] [--out <folder>]
                     [--pip]

The run folder is what record-movie.sh made: masters/instanceN.mkv (the launcher and lobby, captured by window id), video/gameN.mkv
(the game's own frames, recorded by the game, with gameN.mkv.json holding its wall-clock start), audio/
(each process's WAV with a .wav.json beside it holding its wall-clock start), start.json (the
shared start), eventsN.jsonl (events and the activity of each game second) and
eventsN.narration.jsonl (what player N says, in the first person, with the facts behind each line).

The deliverable is two full movies, one per side, each cut into parts of at most --segment
seconds (890 = 14:50): the organiser (instance 1: the Host a game tour, the lobby, then its
play) in movie-organiser/ and the guest (instance 2: the Join a game tour, the lobby, its play)
in movie-guest/. Each part is part-NN.mp4 (the master's picture with that side's own sound, x264
medium crf 20, AAC 192 kbps), part-NN.srt and part-NN.vtt (the same captions as SubRip and
WebVTT), part-NN-voice.tsv (start, end, subject, mood, text;
one speaker; times from the part's start). Subtitles are not burned in.

--pip is the mixed movie for later: the picture-in-picture edit that cuts between the players
at lulls (kept as it was begun; its subtitles are still the sides' first-person lines).

--dry-run prints the edit list and the subtitles and encodes nothing.
"""
import argparse
import json
import os
import re
import subprocess
import sys

# Events worth a cut, in the words of the log's `kind`.
CUT_KINDS = {"age", "city", "battle", "liftoff", "landing", "aircraft", "spacecraft", "curfew"}
# A cut goes this many seconds before its event, so the viewer sees it come.
LEAD = 2.0


class View:
    """What one player's log says: events, the activity of each second, the narrator's lines."""

    def __init__(self, run, number, t0):
        self.events, self.activity, self.lines = [], {}, []
        path = os.path.join(run, "events%d.jsonl" % number)
        for record in read_jsonl(path):
            time = record["wall"] - t0
            if record["kind"] == "activity":
                self.activity[int(time)] = (record["dealt"], record["taken"], record["orders"],
                                            record["moved"], record["busy"])
            else:
                self.events.append((time, record["kind"], record.get("detail", "")))
        self.events.sort()
        for record in read_jsonl(os.path.join(run, "events%d.narration.jsonl" % number)):
            start = record["wall"] - t0
            self.lines.append({"start": start, "end": start + record["seconds"],
                               "player": record["player"], "mood": record["mood"],
                               "text": record["text"]})
        self.lines.sort(key=lambda line: line["start"])

    def speaking(self, second):
        return any(line["start"] < second + 1 and line["end"] > second for line in self.lines)

    def noise(self, second):
        """How much happens in one second of the view (0: a still, silent second)."""
        dealt, taken, orders, moved, _ = self.activity.get(second, (0, 0, 0, False, False))
        return dealt + taken + orders + int(moved) + int(self.speaking(second))

    def busy(self, second):
        return self.activity.get(second, (0, 0, 0, False, False))[4]


def read_jsonl(path):
    if os.path.exists(path):
        with open(path, encoding="utf-8") as lines:
            for line in lines:
                try:
                    yield json.loads(line)
                except ValueError:
                    continue


def lull_at(view, time, length):
    """Whether the `length` seconds up to `time` were still and silent in `view`; and whether
    something was being built, trained or researched in the last of them."""
    last = int(time)
    still = all(view.noise(second) == 0 for second in range(last - int(length + 0.999), last))
    return still, view.busy(last - 1)


def find_cut(view, due, hard_end, lull, prefer_busy_within=10.0):
    """The moment to cut, at or after `due`: the end of a lull, a busy one (waiting to build,
    train or research) if one comes within `prefer_busy_within` seconds of the first. With no
    lull before `hard_end`, the quietest second of the last 10 seconds before it."""
    first = None
    time = due
    while time <= hard_end:
        still, busy = lull_at(view, time, lull)
        if still:
            if busy:
                return time, "lull of %.1f s while something is built, trained or researched" % lull
            if first is None:
                first = time
            if time - first >= prefer_busy_within:
                break
        time += 1.0
    if first is not None:
        return first, "lull of %.1f s" % lull
    seconds = range(int(hard_end - 10), int(hard_end))
    quietest = min(seconds, key=lambda second: (view.noise(second), -second))
    return quietest + 1.0, "no lull by %d s: the quietest second (noise %d)" % (
        hard_end, view.noise(quietest))


def plan(views, play_from, play_to, min_shot, max_shot, lull=2.5, stretch=30.0):
    """The shots of the match: (start, end, main player, why it began), on the masters' clock.

    A shot lasts at least `min_shot` seconds. It is due to end at the next event of the other
    player (LEAD seconds early) or after `max_shot`, but only ends in a lull of the shown
    player's view (see `find_cut`), up to `stretch` seconds late; with no event the main player
    alternates. `views` maps the player (1 or 2) to its View.
    """
    shots = []
    main = 1
    start = play_from
    reason = "the match begins"
    while start < play_to - 0.5:
        other = 3 - main
        due, why = start + max_shot, "no event in %d s: alternate" % max_shot
        for time, kind, detail in views[other].events:
            if kind not in CUT_KINDS:
                continue
            cut = max(time - LEAD, start + min_shot)
            if time > start + min_shot and cut < due:
                due, why = cut, "player %d: %s (%s)" % (other, kind, detail)
                break
        if due + 1.0 >= play_to:
            shots.append((start, play_to, main, reason))
            break
        cut, lull_why = find_cut(views[main], max(due, start + min_shot), due + stretch, lull)
        cut = min(cut, play_to)
        shots.append((start, cut, main, reason))
        start, reason, main = cut, "%s; cut at a %s" % (why, lull_why), other
    return shots


def subtitles(views, shots, first_play):
    """The narrator's lines on the movie's clock: [(start, end, subject, mood, text, shot)].

    Only the main player speaks; a line begun in a shot ends with it. After a cut the narrator
    may open with "Meanwhile, ..." for the newly shown player's latest line of the last 20
    seconds, and what the new player says in the next seconds is left out so the phrases keep
    their pauses.
    """
    out = []
    movie = 0.0
    for index, shot in enumerate(shots):
        start, end, main = shot[:3]
        length = end - start
        if index >= first_play:
            view = views[main]
            quiet_until = start
            if index > first_play:
                recent = [line for line in view.lines if start - 20 < line["start"] <= start]
                if recent:
                    line = recent[-1]
                    text = line["text"]
                    if text.startswith("The "):
                        text = "t" + text[1:]
                    out.append((movie + 0.3, movie + 0.3 + max(2.5, len(text) * 0.07 + 0.8),
                                main, line["mood"], "Meanwhile, " + text, index))
                    quiet_until = start + 0.3 + max(2.5, len(text) * 0.07 + 0.8) + 3.0
            for line in view.lines:
                if start <= line["start"] < end and line["start"] >= quiet_until:
                    shown_end = min(line["end"], end)
                    out.append((movie + line["start"] - start, movie + shown_end - start,
                                main, line["mood"], line["text"], index))
        movie += length
    return sorted(out)


def srt_time(seconds, mark=","):
    millis = int(round(seconds * 1000))
    return "%02d:%02d:%02d%s%03d" % (millis // 3600000, millis // 60000 % 60,
                                      millis // 1000 % 60, mark, millis % 1000)


def write_captions(out, number, mine):
    """Writes part-NN.srt and part-NN.vtt (WebVTT) with the same cues."""
    base = os.path.join(out, "part-%02d" % number)
    with open(base + ".srt", "w", encoding="utf-8") as srt, \
            open(base + ".vtt", "w", encoding="utf-8") as vtt:
        vtt.write("WEBVTT\n\n")
        for i, (a, b, _, _, text) in enumerate(mine, 1):
            srt.write("%d\n%s --> %s\n%s\n\n" % (i, srt_time(a), srt_time(b), text))
            vtt.write("%d\n%s --> %s\n%s\n\n" % (i, srt_time(a, "."), srt_time(b, "."), text))


def parts(lengths, limit):
    """Groups consecutive shots so each group lasts at most `limit` seconds."""
    groups, now, total = [], [], 0.0
    for index, length in enumerate(lengths):
        if now and total + length > limit:
            groups.append(now)
            now, total = [], 0.0
        now.append(index)
        total += length
    if now:
        groups.append(now)
    return groups


def probe(path):
    """(width, height, duration) of a master."""
    out = subprocess.run(
        ["ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries",
         "stream=width,height:format=duration", "-of", "json", path],
        capture_output=True, text=True, check=True).stdout
    data = json.loads(out)
    stream = data["streams"][0]
    return stream["width"], stream["height"], float(data["format"]["duration"])


def clock(seconds):
    return "%02d:%02d:%04.1f" % (seconds // 3600, seconds % 3600 // 60, seconds % 60)


def encode_shot(run, out, size, shot, index):
    """One shot to its own file; the sound is always instance 1's, from the same moments."""
    start, end, main, _ = shot[:4]
    other = 3 - main
    width, height = size
    inset_w = width // 4 // 2 * 2
    inset_h = height // 4 // 2 * 2
    master = lambda n: os.path.join(run, "masters", "instance%d.mkv" % n)
    seek = ["-ss", "%.3f" % start, "-t", "%.3f" % (end - start)]
    command = ["ffmpeg", "-y", "-loglevel", "error"]
    command += seek + ["-i", master(main)]
    full = len(shot) > 4 and shot[4] == "full"
    if full:
        graph = "[0:v]format=yuv420p[v]"
        audio_input = 1
    else:
        command += seek + ["-i", master(other)]
        graph = ("[1:v]scale=%d:%d,pad=iw+6:ih+6:3:3:color=0xe8c98a[inset];"
                 "[0:v][inset]overlay=W-w-24:H-h-24,format=yuv420p[v]" % (inset_w, inset_h))
        audio_input = 2
    command += seek + ["-i", master(1)]
    command += ["-filter_complex", graph, "-map", "[v]", "-map", "%d:a?" % audio_input,
                "-c:v", "libx264", "-preset", "veryfast", "-crf", "21", "-r", "30",
                "-g", "60", "-c:a", "aac", "-b:a", "192k", "-ar", "48000"]
    path = os.path.join(out, "shots", "shot_%03d.mkv" % index)
    command.append(path)
    subprocess.run(command, check=True)
    return path


def mix_audio(run, number, t0, out):
    """The side's sound on the masters' clock: the launcher process's WAV and the game's, each
    placed at its wall-clock start. Returns the file, or None when there is no sound."""
    inputs, delays = [], []
    for role in ("launcher", "game"):
        wav = os.path.join(run, "audio", "%s%d.wav" % (role, number))
        side = wav + ".json"
        if os.path.exists(wav) and os.path.exists(side) and os.path.getsize(wav) > 44:
            with open(side, encoding="utf-8") as f:
                delays.append(max(0, int((json.load(f)["start_wall"] - t0) * 1000)))
            inputs.append(wav)
    if not inputs:
        return None
    command = ["ffmpeg", "-y", "-loglevel", "error"]
    for wav in inputs:
        command += ["-i", wav]
    graph = ";".join("[%d:a]adelay=%d:all=1[a%d]" % (i, d, i) for i, d in enumerate(delays))
    graph += ";" + "".join("[a%d]" % i for i in range(len(inputs)))
    graph += "amix=inputs=%d:normalize=0:duration=longest[mix]" % len(inputs)
    target = os.path.join(out, "mix.wav")
    subprocess.run(command + ["-filter_complex", graph, "-map", "[mix]", target], check=True)
    return target


def last_picture(path, before):
    """The time of the last picture of the capture that is not black, before `before` seconds."""
    out = subprocess.run(["ffmpeg", "-hide_banner", "-t", "%.3f" % before, "-i", path, "-vf",
                          "blackdetect=d=0.2:pix_th=0.06", "-an", "-f", "null", "-"],
                         capture_output=True, text=True, check=False).stderr
    starts = [float(x) for x in re.findall(r"black_start:([0-9.]+)", out)]
    ends = [float(x) for x in re.findall(r"black_end:([0-9.]+)", out)]
    # a black stretch that runs to the end of the capture: the picture ends where it starts
    if starts and (len(ends) < len(starts) or ends[-1] >= before - 0.5):
        return max(0.5, starts[-1] - 0.05)
    return before


def game_segments(run, number):
    """The game's recording files in order, each with its sidecar: video/gameN.mkv, then
    gameN.1.mkv, gameN.2.mkv, ... (the game starts a new file when its window changes size)."""
    found = []
    for name in sorted(os.listdir(os.path.join(run, "video"))):
        if re.fullmatch(r"game%d(\.\d+)?\.mkv" % number, name):
            side = os.path.join(run, "video", name + ".json")
            if os.path.exists(side):
                with open(side, encoding="utf-8") as f:
                    found.append((os.path.join(run, "video", name), json.load(f)))
    found.sort(key=lambda item: item[1]["start_wall"])
    return found


def compose(run, number, t0, out):
    """The side's picture on the masters' clock: the launcher and lobby capture up to the moment
    the game's own recording begins, then that recording (its files in turn, each fitted to the
    biggest size). The last lobby picture is held across any gap. Returns (file, duration), or
    (None, None) when there is no game recording."""
    segments = game_segments(run, number)
    pre = os.path.join(run, "masters", "instance%d.mkv" % number)
    if not segments:
        return None, None
    width = max(info["width"] for _, info in segments)
    height = max(info["height"] for _, info in segments)
    begin = max(0.5, segments[0][1]["start_wall"] - t0)
    last = last_picture(pre, begin)
    fit = ("scale=%d:%d:force_original_aspect_ratio=decrease,pad=%d:%d:(ow-iw)/2:(oh-ih)/2:black,"
           "format=yuv420p" % (width, height, width, height))
    inputs = ["-i", pre]
    parts = ["[0:v]trim=end=%.3f,setpts=PTS-STARTPTS,fps=30,tpad=stop_mode=clone:stop_duration=%.3f,"
             "%s[v0]" % (last, max(0.0, begin - last), fit)]
    clock_end = begin
    last_wall = 0.0
    for n in (1, 2):
        for record in read_jsonl(os.path.join(run, "events%d.jsonl" % n)):
            last_wall = max(last_wall, record["wall"])
    for index, (path, info) in enumerate(segments, 1):
        inputs += ["-i", path]
        gap = max(0.0, (info["start_wall"] - t0) - clock_end) if index > 1 else 0.0
        length = probe(path)[2]
        # A recording that could not keep 30 frames a second (a busy computer) holds fewer frames
        # than its wall-clock time: it is stretched to the time it covered, so that the picture
        # keeps step with the sound and the logs (frames are repeated).
        end_wall = segments[index][1]["start_wall"] if index < len(segments) else last_wall
        stretch = max(1.0, (end_wall - info["start_wall"]) / length) if length > 1 else 1.0
        parts.append("[%d:v]setpts=(PTS-STARTPTS)*%.5f,fps=30,tpad=start_mode=clone:start_duration=%.3f,%s[v%d]"
                     % (index, stretch, gap, fit, index))
        clock_end = max(clock_end, info["start_wall"] - t0) + length * stretch
    names = "".join("[v%d]" % i for i in range(len(segments) + 1))
    graph = ";".join(parts) + ";%sconcat=n=%d:v=1:a=0[v]" % (names, len(segments) + 1)
    target = os.path.join(out, "picture.mkv")
    subprocess.run(["ffmpeg", "-y", "-loglevel", "error"] + inputs +
                   ["-filter_complex", graph, "-map", "[v]", "-c:v", "libx264",
                    "-preset", "superfast", "-crf", "14", target], check=True)
    return target, probe(target)[2]


def first_picture(path):
    """Seconds until the first frame that is not black (the launcher window's first frame)."""
    out = subprocess.run(["ffmpeg", "-hide_banner", "-t", "30", "-i", path, "-vf",
                          "blackdetect=d=0.2:pix_th=0.06", "-an", "-f", "null", "-"],
                         capture_output=True, text=True, check=False).stderr
    match = re.search(r"black_start:0 black_end:([0-9.]+)", out)
    return float(match.group(1)) if match else 0.0


def loudnorm_filter(audio, begin, length):
    """A two-pass loudnorm filter (about -16 LUFS) for this stretch of the sound."""
    target = "loudnorm=I=-16:TP=-1.5:LRA=11"
    out = subprocess.run(["ffmpeg", "-hide_banner", "-ss", "%.3f" % begin, "-t", "%.3f" % length,
                          "-i", audio, "-af", target + ":print_format=json", "-f", "null", "-"],
                         capture_output=True, text=True, check=False).stderr
    try:
        data = json.loads(out[out.rindex("{"):out.rindex("}") + 1])
        if data["input_i"] in ("-inf", "inf"):
            return "anull"
        return ("%s:measured_I=%s:measured_TP=%s:measured_LRA=%s:measured_thresh=%s:"
                "offset=%s:linear=true" % (target, data["input_i"], data["input_tp"],
                                           data["input_lra"], data["input_thresh"],
                                           data["target_offset"]))
    except (ValueError, KeyError):
        return target


# Every frame of the movies is exactly this size.
OUT_W, OUT_H = 1920, 1080
FIT = ("scale=%d:%d:force_original_aspect_ratio=decrease,pad=%d:%d:(ow-iw)/2:(oh-ih)/2:black,"
       "format=yuv420p" % (OUT_W, OUT_H, OUT_W, OUT_H))


def side_movie(args, run, view, number, t0, name, duration):
    """One side's movie: parts of at most --segment seconds of its picture, with its narration."""
    out = os.path.join(args.out or run, "movie-" + name)
    start = next(t for t, k, _ in view.events if k == "start")
    os.makedirs(out, exist_ok=True) if not args.dry_run else None
    master, real = (None, None) if args.dry_run else compose(run, number, t0, out)
    lead = 0.0 if args.dry_run else first_picture(
        os.path.join(run, "masters", "instance%d.mkv" % number))
    if real:
        duration = real - 0.2
    duration -= lead
    count = max(1, int(-(-duration // args.segment)))
    print("%s (instance %d): the tour and lobby to %s, play to %s, %d part(s)" % (
        name, number, clock(start), clock(duration), count))
    plan_parts = []
    for part in range(count):
        begin = part * args.segment
        end = min(duration, begin + args.segment)
        mine = []
        for line in view.lines:
            if begin <= line["start"] - lead < end:
                mine.append((line["start"] - lead - begin, min(line["end"] - lead, end) - begin,
                             "player %d" % number, line["mood"], line["text"]))
        plan_parts.append((begin, end, mine))
        print("  part %02d  %s - %s  %d lines" % (part + 1, clock(begin), clock(end), len(mine)))
        for a, b, _, mood, text in mine:
            print("      %s  [%s] %s" % (clock(a), mood, text))
    if args.dry_run:
        return
    audio = mix_audio(run, number, t0, out)
    master = master or os.path.join(run, "masters", "instance%d.mkv" % number)
    for part, (begin, end, mine) in enumerate(plan_parts, 1):
        # The movie starts at the first picture: master time = movie time + lead.
        seek = ["-ss", "%.3f" % (begin + lead), "-t", "%.3f" % (end - begin)]
        plain = os.path.join(out, "part-%02d.mp4" % part)
        command = ["ffmpeg", "-y", "-loglevel", "error"] + seek + ["-i", master]
        if audio:
            command += seek + ["-i", audio, "-map", "0:v", "-map", "1:a",
                               "-af", loudnorm_filter(audio, begin + lead, end - begin),
                               "-c:a", "aac", "-b:a", "192k", "-ar", "48000"]
        command += ["-vf", FIT, "-c:v", "libx264", "-preset", "medium", "-crf", "20", plain]
        subprocess.run(command, check=True)
        write_captions(out, part, mine)
        with open(os.path.join(out, "part-%02d-voice.tsv" % part), "w", encoding="utf-8") as f:
            f.write("start\tend\tsubject\tmood\ttext\n")
            for a, b, who, mood, text in mine:
                f.write("%.2f\t%.2f\t%s\t%s\t%s\n" % (a, b, who, mood, text))
        print("wrote %s/part-%02d (%d lines)" % (out, part, len(mine)))
    for temporary in (audio, master if master and master.endswith("picture.mkv") else None):
        if temporary:
            os.remove(temporary)


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("run")
    parser.add_argument("--dry-run", action="store_true")
    parser.add_argument("--segment", type=float, default=890.0)
    parser.add_argument("--min-shot", type=float, default=20.0)
    parser.add_argument("--max-shot", type=float, default=60.0)
    parser.add_argument("--limit", type=float, default=0.0, help="seconds of play to use (0: all)")
    parser.add_argument("--out", default="")
    parser.add_argument("--pip", action="store_true", help="the mixed picture-in-picture movie")
    args = parser.parse_args()
    run = args.run
    out = args.out or os.path.join(run, "movie")
    with open(os.path.join(run, "start.json"), encoding="utf-8") as f:
        t0 = json.load(f)["t0"]
    views = {n: View(run, n, t0) for n in (1, 2)}
    starts = {n: next((t for t, k, _ in views[n].events if k == "start"), None) for n in (1, 2)}
    if None in starts.values():
        sys.exit("an event log has no match start: %r" % (starts,))
    size = (1920, 1080)
    ends = [1.0e9, 1.0e9]
    if args.pip and all(os.path.exists(os.path.join(run, "masters", "instance%d.mkv" % n))
                        for n in (1, 2)):
        for n in (1, 2):
            w, h, duration = probe(os.path.join(run, "masters", "instance%d.mkv" % n))
            size, ends[n - 1] = (w, h), duration
    for n in (1, 2):
        if ends[n - 1] > 1.0e8:  # no master (a dry run on logs alone): the logs' last moment
            seen = [t for t, _, _ in views[n].events] + list(views[n].activity)
            ends[n - 1] = max(seen + [starts[n]]) + 5.0
    if not args.pip:
        for n, name in ((1, "organiser"), (2, "guest")):
            side_movie(args, run, views[n], n, t0, name, ends[n - 1] - 0.5)
        return
    play_from = max(starts.values())
    play_to = min(ends) - 1.0
    if args.limit:
        play_to = min(play_to, play_from + args.limit)
    shots = [(0.0, starts[1], 1, "instance 1: the launcher tour and the lobby", "full"),
             (0.0, starts[2], 2, "instance 2: joining the game", "full")]
    shots += plan(views, play_from, play_to, args.min_shot, args.max_shot)
    lengths = [s[1] - s[0] for s in shots]
    groups = parts(lengths, args.segment)
    lines = subtitles(views, shots, 2)
    movie_time = 0.0
    print("movie     main  master time               why")
    for index, shot in enumerate(shots):
        part = next(i for i, g in enumerate(groups) if index in g) + 1
        print("%s  %-4s %s - %s  part %d  %s" % (
            clock(movie_time), "p%d" % shot[2], clock(shot[0]), clock(shot[1]), part, shot[3]))
        for line in lines:
            if line[5] == index:
                print("             %s  [%s] %s" % (clock(line[0]), line[3], line[4]))
        movie_time += lengths[index]
    print("%d shots, %s in %d parts of at most %.0f s" % (
        len(shots), clock(movie_time), len(groups), args.segment))
    if args.dry_run:
        return
    os.makedirs(os.path.join(out, "shots"), exist_ok=True)
    files = [encode_shot(run, out, size, shot, i) for i, shot in enumerate(shots)]
    starts_at = [sum(lengths[:i]) for i in range(len(shots))]
    for number, group in enumerate(groups, 1):
        begin, end = starts_at[group[0]], starts_at[group[-1]] + lengths[group[-1]]
        listing = os.path.join(out, "part-%02d.txt" % number)
        with open(listing, "w", encoding="utf-8") as f:
            for index in group:
                f.write("file '%s'\n" % os.path.abspath(files[index]))
        plain = os.path.join(out, "part-%02d.mp4" % number)
        subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-f", "concat", "-safe", "0",
                        "-i", listing, "-c", "copy", plain], check=True)
        os.remove(listing)
        mine = [(a - begin, min(b, end) - begin, who, mood, text) for a, b, who, mood, text, _
                in lines if begin <= a < end]
        write_captions(out, number, mine)
        with open(os.path.join(out, "part-%02d-voice.tsv" % number), "w", encoding="utf-8") as f:
            f.write("start\tend\tsubject\tmood\ttext\n")
            for a, b, who, mood, text in mine:
                f.write("%.2f\t%.2f\tplayer %d\t%s\t%s\n" % (a, b, who, mood, text))
        print("wrote part-%02d (%d lines)" % (number, len(mine)))


if __name__ == "__main__":
    main()
