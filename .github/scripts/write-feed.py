#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""Writes a channel's feed (desktop/update/src/feed.rs) for a published release:
its version, name, notes page, and each file with its download address and
the SHA-256 from the release's SHA256SUMS.txt (or the local copy given with
--sums, the one the release was made with). Only files the sums list are in
it, so the apps never get a file without a hash to check. All of them have to be
on the release, with the hash GitHub has for them: a feed without the APK would tell
every phone that it's up to date, and one for a changed file could never be installed.

The feed also says when it's written: `signed_at`, and `seq`, which only
grows from one feed of a channel to the next. Both are the time now in Unix
seconds (the feed is signed moments later), so no workflow keeps a counter.
The apps refuse a feed with a lower `seq` than one they already took (an old
feed served again) and read one signed too long ago as "no update known".
Apps from before these fields ignore them.

`oldest_ok` is the version in oldest-ok.txt beside this: a PC doesn't go back
below it. Raise it when a release fixes a hole that older versions have.

    write-feed.py [--sums SHA256SUMS.txt] <stable|nightly> <tag> <name> <out.json>

Reads the release with `gh` (GH_TOKEN, GITHUB_REPOSITORY)."""

import argparse
import json
import os
import re
import subprocess
import sys
import time
from pathlib import Path

SCHEMA = 1
# The only addresses apps up to 0.1.8 take a file from, and the only ones they open for the notes. A
# feed names them also when the repository belongs to somebody else by now: those apps drop every
# other file. GitHub sends the old address on. Newer apps take the project's releases under any owner
# (desktop/update/src/feed.rs, AppUpdater.kt).
APPS_PROJECT = "https://github.com/thtbee/nectarlink/"
APPS_DOWNLOADS = APPS_PROJECT + "releases/download/"
OLDEST_OK = Path(__file__).with_name("oldest-ok.txt")


def gh(*args: str) -> str:
    return subprocess.check_output(["gh", *args, "--repo", os.environ["GITHUB_REPOSITORY"]], text=True)


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--sums")
    parser.add_argument("channel")
    parser.add_argument("tag")
    parser.add_argument("name")
    parser.add_argument("out")
    args = parser.parse_args()
    channel, tag, name, out = args.channel, args.tag, args.name, args.out
    if channel not in ("stable", "nightly"):
        sys.exit(f"unknown channel {channel}")
    version = tag.removeprefix("v")
    nightly = re.fullmatch(r"\d+\.\d+\.\d+-nightly\.\d+", version)
    if (channel == "nightly") != bool(nightly) or not re.fullmatch(r"\d+\.\d+\.\d+(-nightly\.\d+)?", version):
        sys.exit(f"{tag} isn't a {channel} build")
    release = json.loads(gh("release", "view", tag, "--json", "publishedAt,assets,isDraft"))
    if release["isDraft"]:
        sys.exit(f"{tag} isn't published")
    if args.sums:
        with open(args.sums, encoding="utf-8") as f:
            sums_text = f.read()
    else:
        sums_text = gh("release", "download", tag, "--pattern", "SHA256SUMS.txt", "--output", "-")
    sums = {}
    for line in sums_text.splitlines():
        parts = line.split()
        if len(parts) == 2 and re.fullmatch(r"[0-9a-f]{64}", parts[0]):
            sums[parts[1].lstrip("*")] = parts[0]
    prefix = f"https://github.com/{os.environ['GITHUB_REPOSITORY']}/releases/download/"
    assets = {a["name"]: a for a in release["assets"] if a["url"].startswith(prefix)}
    if not sums:
        sys.exit(f"{tag} has no files listed in its sums")
    for file, sha256 in sums.items():
        there = assets.get(file)
        if not there or there.get("state", "uploaded") != "uploaded":
            sys.exit(f"{file} is in {tag}'s sums and not on the release")
        # GitHub's own; releases from before mid-2025 have none.
        if (there.get("digest") or f"sha256:{sha256}") != f"sha256:{sha256}":
            sys.exit(f"{file} on the release isn't the one in {tag}'s sums")
    files = [
        {"name": n, "url": APPS_DOWNLOADS + assets[n]["url"].removeprefix(prefix), "sha256": sums[n], "size": assets[n]["size"]}
        for n in sums
    ]
    oldest_ok = OLDEST_OK.read_text(encoding="utf-8").strip()
    if not re.fullmatch(r"\d+\.\d+\.\d+(-nightly\.\d+)?", oldest_ok):
        sys.exit(f"{OLDEST_OK} isn't a version")
    now = int(time.time())
    feed = {
        "schema": SCHEMA,
        "channel": channel,
        "version": version,
        "name": name or None,
        "published": release["publishedAt"],
        "notes": f"{APPS_PROJECT}releases/tag/{tag}",
        "files": sorted(files, key=lambda f: f["name"]),
        "oldest_ok": oldest_ok,
        "seq": now,
        "signed_at": now,
    }
    with open(out, "w", encoding="utf-8") as f:
        json.dump(feed, f, indent=2)
        f.write("\n")
    print(json.dumps(feed, indent=2))


if __name__ == "__main__":
    main()
