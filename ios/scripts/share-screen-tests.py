#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""Splits the screen tests into shares of about the same length.

    python3 ios/scripts/share-screen-tests.py <share>/<shares>     e.g. 2/4

Prints the tests of that share, one per line, as xcodebuild's -only-testing takes them.
Every test is in exactly one share, so a new one needs nothing here. What takes the time is
opening the app, so a test counts by how often it does that.
"""

import re
import sys
from pathlib import Path

TESTS = Path(__file__).resolve().parents[1] / "UITests"
BUNDLE = "NectarLinkUITests"
CLASS = re.compile(r"^(?:@\w+\s+)*(?:final )?class (\w+): \w+ \{\n(.*?)^\}", re.M | re.S)
# A method on lines of its own, or all on one.
METHOD = re.compile(r"^    (?:@\w+ )*(?:private )?func (\w+)\((?:[^{\n]|\n        |\n    \))*\{(?: (.*?)\}$|\n(.*?)^    \})", re.M | re.S)
OPENS = {"launch", "open"}
# How often a loop goes round isn't always written where it is: about this often.
ROUNDS = 6


def weight(body, helpers=()):
    """About how often a method opens the app, by itself or through its class's `helpers`."""
    helpers = dict(helpers)
    calls = lambda text: sum(1 if name in OPENS else helpers.get(name, 0) for name in re.findall(r"\b(\w+)\(", text))
    loops = re.findall(r"^( +)for [^\n]*\{\n(.*?)^\1\}", body, re.M | re.S)
    return calls(body) + sum(calls(loop) for _, loop in loops) * (ROUNDS - 1)


def tests(sources):
    """Each test as Class/test, with its weight."""
    found = {}
    for source in sources:
        for name, members in CLASS.findall(source):
            methods = {method: one or more for method, one, more in METHOD.findall(members)}
            helpers = {m: weight(body) for m, body in methods.items() if not m.startswith("test") and m not in OPENS}
            for method, body in methods.items():
                if method.startswith("test"):
                    found[f"{name}/{method}"] = max(1, weight(body, helpers))
    return found


def shares(found, count):
    """The longest test first, each to the share with the least so far."""
    split = [[] for _ in range(count)]
    size = [0] * count
    for name, length in sorted(found.items(), key=lambda item: (-item[1], item[0])):
        least = size.index(min(size))
        split[least].append(name)
        size[least] += length
    return [sorted(names) for names in split]


def main(argv):
    match = re.fullmatch(r"(\d+)/(\d+)", argv[1]) if len(argv) == 2 else None
    if not match or not 1 <= int(match[1]) <= int(match[2]):
        sys.exit(f"usage: {argv[0]} <share>/<shares>")
    found = tests(p.read_text(encoding="utf-8") for p in sorted(TESTS.rglob("*.swift")))
    for name in shares(found, int(match[2]))[int(match[1]) - 1]:
        print(f"{BUNDLE}/{name}")


if __name__ == "__main__":
    main(sys.argv)
