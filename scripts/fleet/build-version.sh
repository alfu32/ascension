#!/bin/sh
# Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
# Builds one game version for the server fleet (task 189, app/docs/server-fleet.md section 4):
# fetch the tags, check out the tag in a build tree, build rom-cli with one job at low priority,
# check the rules, and install the binary as $ROM_FLEET_ROOT/bin/rom-<tag>.
# The fleet runs it with one argument, the tag, already checked against ^[0-9]+\.[0-9]+\.[0-9]+$;
# it is checked again here. Nothing else reaches this script from outside.
set -eu

tag="${1:-}"
if ! printf '%s\n' "$tag" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+$'; then
    echo "usage: build-version.sh <major.minor.patch>" >&2
    exit 2
fi

root="${ROM_FLEET_ROOT:-$HOME/ascension-fleet}"
tree="${ROM_FLEET_BUILD_TREE:-$root/build}"
repo="${ROM_FLEET_REPO:-https://github.com/alfu32/ascension.git}"

if [ ! -d "$tree/.git" ]; then
    echo "cloning the repository into the build tree"
    git clone --quiet "$repo" "$tree"
fi
cd "$tree"
echo "fetching tags"
git fetch --quiet --force --tags origin
if ! git rev-parse -q --verify "refs/tags/$tag^{commit}" >/dev/null; then
    echo "no tag $tag upstream" >&2
    exit 3
fi
git checkout --quiet --force --detach "refs/tags/$tag"
echo "building $tag (one job, low priority; this takes a few minutes)"
cd app
CARGO_BUILD_JOBS=1 nice -n 19 cargo build --release --locked -p rom-cli
echo "checking the rules"
rules="$(mktemp)"
./target/release/rom build-rules --schema db/schema.sql --seed db/seed.sql --out "$rules"
rm -f "$rules"
mkdir -p "$root/bin"
install -m 0755 target/release/rom "$root/bin/rom-$tag.new"
mv -f "$root/bin/rom-$tag.new" "$root/bin/rom-$tag"
echo "installed version $tag"
