#!/usr/bin/env python3
# Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
"""Check that every source file of the project starts with the copyright notice (task 178).

    python3 -I scripts/release/check_headers.py         list missing notices, exit 1 if any
    python3 -I scripts/release/check_headers.py --fix   add the notice where it is missing

The notice goes on the first line in the file's comment syntax, after a `#!` line, a Python
encoding line, a GLSL `#version` line, an XML declaration or an HTML doctype. Files are the
ones git tracks; vendored code, third-party licences, generated output, JSON, Markdown and
binary assets are left out. Only Python's standard library.
"""

import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]

NOTICE = "Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root."

# Comment syntax: line prefix and suffix around the notice.
STYLES = {
    "slash": ("// ", ""),
    "hash": ("# ", ""),
    "dash": ("-- ", ""),
    "block": ("/* ", " */"),
    "markup": ("<!-- ", " -->"),
}

# File type label, comment style, by file name suffix.
SUFFIXES = {
    ".rs": ("Rust", "slash"),
    ".py": ("Python", "hash"),
    ".sh": ("shell", "hash"),
    ".sql": ("SQL", "dash"),
    ".vs": ("shader", "slash"),
    ".fs": ("shader", "slash"),
    ".glsl": ("shader", "slash"),
    ".js": ("JavaScript", "slash"),
    ".jsx": ("JavaScript", "slash"),
    ".css": ("CSS", "block"),
    ".html": ("HTML", "markup"),
    ".svg": ("SVG", "markup"),
    ".toml": ("TOML", "hash"),
    ".yml": ("YAML", "hash"),
    ".yaml": ("YAML", "hash"),
    ".xml": ("XML", "markup"),
    ".wxs": ("XML", "markup"),
    ".ps1": ("PowerShell", "hash"),
    ".cmake": ("CMake", "hash"),
    ".conf": ("config", "hash"),
    ".service": ("config", "hash"),
    ".desktop": ("config", "hash"),
}

# Files without a suffix, by name.
NAMES = {
    "AppRun": ("shell", "hash"),
}

# Left out: vendored and generated trees (any path below one of these folders).
EXCLUDED_DIRS = (
    "app/vendor/",
    "packaging/microsoft-store-kit/documentation/",
)
# Folder names never checked wherever they appear: build output.
EXCLUDED_PARTS = {"target", "dist", "node_modules", ".git"}
# SVG is checked only as the game's own vector art; elsewhere it is generated artwork.
SVG_DIRS = ("app/assets/",)

CODING = re.compile(r"^[ \t\f]*#.*?coding[:=][ \t]*[-\w.]+")
PROLOGUE = re.compile(r"^\s*(<\?xml|<!doctype)", re.IGNORECASE)


def kind(path: str):
    """(type label, style) of a repository-relative path, or None when it is not checked."""
    parts = path.split("/")
    if any(p in EXCLUDED_PARTS for p in parts[:-1]):
        return None
    if path.startswith(EXCLUDED_DIRS):
        return None
    name = parts[-1]
    if name.startswith("LICENSE"):
        return None
    if name in NAMES:
        return NAMES[name]
    suffix = Path(name).suffix
    found = SUFFIXES.get(suffix)
    if found and suffix == ".svg" and not path.startswith(SVG_DIRS):
        return None
    return found


def notice_line(style: str) -> str:
    """The notice in one comment style, without a line ending."""
    before, after = STYLES[style]
    return before + NOTICE + after


def position(lines: list, label: str, style: str) -> int:
    """Index of the line the notice belongs on."""
    at = 0
    if style == "hash" and lines and lines[0].startswith("#!"):
        at = 1
    if label == "Python":
        for i in range(min(2, len(lines))):
            if i >= at and CODING.match(lines[i]):
                at = i + 1
                break
    if label == "shader" and lines and lines[0].startswith("#version"):
        at = 1
    if style == "markup" and lines and PROLOGUE.match(lines[0]):
        at = 1
    return at


def has_notice(text: str, label: str, style: str) -> bool:
    """Whether `text` carries the notice where it belongs."""
    lines = text.lstrip("﻿").splitlines()
    at = position(lines, label, style)
    return at < len(lines) and lines[at].rstrip() == notice_line(style)


def with_notice(text: str, label: str, style: str) -> str:
    """`text` with the notice where it belongs (moved there if it sits elsewhere at the top)."""
    bom = "﻿" if text.startswith("﻿") else ""
    lines = text[len(bom):].splitlines(keepends=True)
    line = notice_line(style)
    lines = [l for i, l in enumerate(lines) if not (i < 4 and l.rstrip() == line)]
    ending = "\r\n" if lines and lines[0].endswith("\r\n") else "\n"
    at = position([l.rstrip("\r\n") for l in lines], label, style)
    if at > 0 and not lines[at - 1].endswith("\n"):
        lines[at - 1] += ending
    lines.insert(at, line + ending)
    return bom + "".join(lines)


def tracked(root: Path) -> list:
    """Repository-relative paths of the files to consider: git's tracked files that exist, or
    every file under `root` when it is not a git work tree."""
    try:
        out = subprocess.run(
            ["git", "-C", str(root), "ls-files", "-z"],
            check=True, capture_output=True,
        ).stdout.decode()
        paths = [p for p in out.split("\0") if p]
    except (OSError, subprocess.CalledProcessError):
        paths = [p.relative_to(root).as_posix() for p in root.rglob("*")]
    return sorted(p for p in paths if (root / p).is_file() and not (root / p).is_symlink())


def scan(root: Path, fix: bool = False):
    """Checks (and with `fix`, repairs) every source file under `root`. Returns the counts of
    checked files by type and the paths that lack the notice (before any fix)."""
    counts, missing = {}, []
    for path in tracked(root):
        found = kind(path)
        if found is None:
            continue
        label, style = found
        counts[label] = counts.get(label, 0) + 1
        file = root / path
        text = file.read_bytes().decode("utf-8")
        if has_notice(text, label, style):
            continue
        missing.append(path)
        if fix:
            file.write_bytes(with_notice(text, label, style).encode("utf-8"))
    return counts, missing


def main(argv: list) -> int:
    fix = "--fix" in argv
    counts, missing = scan(ROOT, fix)
    total = sum(counts.values())
    summary = ", ".join(f"{label} {n}" for label, n in sorted(counts.items()))
    print(f"checked {total} files: {summary}")
    if not missing:
        print("every file carries the copyright notice")
        return 0
    if fix:
        print(f"added the notice to {len(missing)} files")
        for path in missing:
            print(f"  {path}")
        return 0
    print(f"{len(missing)} files lack the copyright notice "
          f"(run python3 scripts/release/check_headers.py --fix):", file=sys.stderr)
    for path in missing:
        print(f"  {path}", file=sys.stderr)
    return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
