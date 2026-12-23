#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Splits the screen tests into shares of about the same length.

    python3 ios/scripts/share-screen-tests.py <share>/<shares>     e.g. 2/3

Prints the test classes of that share, one per line, as xcodebuild's -only-testing takes
them. Every class is in exactly one share, so a new one needs nothing here. What takes the
time is opening the app, so a class counts by how often it does that.
"""

import re
import sys
from pathlib import Path

TESTS = Path(__file__).resolve().parents[1] / "UITests"
BUNDLE = "NectarLinkUITests"
CLASS = re.compile(r"^(?:@\w+\s+)*(?:final )?class (\w+): \w+ \{\n(.*?)^\}", re.M | re.S)


def classes(sources):
    """Each test class with how much there is to do in it."""
    found = {}
    for source in sources:
        for name, body in CLASS.findall(source):
            tests = len(re.findall(r"^\s+func test\w+\(", body, re.M))
            if tests:
                found[name] = max(tests, len(re.findall(r"\blaunch\(|\bopen\(", body)))
    return found


def shares(found, count):
    """The biggest class first, each to the share with the least so far."""
    split = [[] for _ in range(count)]
    size = [0] * count
    for name, weight in sorted(found.items(), key=lambda item: (-item[1], item[0])):
        least = size.index(min(size))
        split[least].append(name)
        size[least] += weight
    return [sorted(names) for names in split]


def main(argv):
    match = re.fullmatch(r"(\d+)/(\d+)", argv[1]) if len(argv) == 2 else None
    if not match or not 1 <= int(match[1]) <= int(match[2]):
        sys.exit(f"usage: {argv[0]} <share>/<shares>")
    found = classes(p.read_text(encoding="utf-8") for p in sorted(TESTS.rglob("*.swift")))
    for name in shares(found, int(match[2]))[int(match[1]) - 1]:
        print(f"{BUNDLE}/{name}")


if __name__ == "__main__":
    main(sys.argv)
