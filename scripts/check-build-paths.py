#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""Checks that a release build names no folder of the machine that built it.

Looks for a user's folder on Windows (C:\\Users\\...) and for the home of GitHub's
runners on Linux and macOS, in plain and in UTF-16 text (Windows' asserts). An .apk
is looked through library by library. scripts/build-paths.py keeps them out.

    python3 scripts/check-build-paths.py target/release/nectarlink-desktop.exe
    python3 scripts/check-build-paths.py app-github-release-unsigned.apk
"""

import re
import sys
import zipfile
from collections import Counter

TEXT = rb"[\x20-\x7e]"
PATHS = re.compile(
    rb"(?:[A-Za-z]:[\\/]{1,2}Users[\\/]|/home/runner(?![a-z])|/Users/runner(?![a-z]))" + TEXT + rb"{0,200}"
)
WIDE = re.compile(rb"[A-Za-z]\0:\0(?:[\\/]\0){1,2}U\0s\0e\0r\0s\0[\\/]\0(?:" + TEXT + rb"\0){0,200}")

# Paths that may stay, each with why. None so far: on Windows the C libraries' own
# would be, if cargo's folder weren't moved out of the user's.
EXCEPTIONS: list[tuple[re.Pattern[str], str]] = []


def paths_in(data: bytes) -> list[str]:
    """The build machine's paths in `data` that aren't excepted."""
    found = [m.group(0).decode("latin-1") for m in PATHS.finditer(data)]
    found += [m.group(0)[::2].decode("latin-1") for m in WIDE.finditer(data)]
    return [p for p in found if not any(rule.search(p) for rule, _ in EXCEPTIONS)]


def parts(path: str) -> list[tuple[str, bytes]]:
    """What's in the file at `path` to look through, by name."""
    if not path.endswith(".apk"):
        with open(path, "rb") as file:
            return [(path, file.read())]
    with zipfile.ZipFile(path) as apk:
        return [(f"{path}!{n}", apk.read(n)) for n in apk.namelist() if n.endswith((".so", ".dex"))]


def main(paths: list[str]) -> int:
    if not paths:
        print(__doc__, file=sys.stderr)
        return 2
    failed = 0
    for path in paths:
        looked = parts(path)
        if not looked:
            print(f"{path}: nothing in it to look through", file=sys.stderr)
            failed = 1
        for name, data in looked:
            found = paths_in(data)
            if not found:
                print(f"{name}: no paths of the build machine")
                continue
            failed = 1
            print(f"{name}: {len(found)} paths of the build machine, such as", file=sys.stderr)
            # One for each folder, so one library doesn't hide the others.
            folders = Counter(re.split(r"[\\/](?=[^\\/]*$)", p)[0][:140] for p in found)
            for folder, count in folders.most_common(20):
                print(f"  {count:5} {folder}", file=sys.stderr)
    return failed


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
