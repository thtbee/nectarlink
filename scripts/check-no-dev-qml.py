#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Checks that a release build of the desktop app has no dev-only QML loading.

Loading the app's QML from a folder (--qml-from, NECTARLINK_QML_FROM) exists
only in debug builds. This scans the built executable for the strings that
code carries and fails if a release build has any of them. With
--expect-present it checks a debug build has all of them, so the scan is
known to find them.

    python3 scripts/check-no-dev-qml.py target/release/nectarlink-desktop.exe
    python3 scripts/check-no-dev-qml.py --expect-present target/debug/nectarlink-desktop.exe
"""

import sys

MARKERS = [b"--qml-from", b"NECTARLINK_QML_FROM", b"DevQmlUrlInterceptor", b"dev-qml: "]


def main(argv: list[str]) -> int:
    expect_present = "--expect-present" in argv
    paths = [a for a in argv if a != "--expect-present"]
    if len(paths) != 1:
        print(__doc__, file=sys.stderr)
        return 2
    data = open(paths[0], "rb").read()
    found = [m.decode() for m in MARKERS if m in data]
    if expect_present:
        missing = [m.decode() for m in MARKERS if m not in data]
        if missing:
            print(f"{paths[0]}: the debug build lacks {missing}", file=sys.stderr)
            return 1
        print(f"{paths[0]}: has dev-only QML loading, as a debug build should")
        return 0
    if found:
        print(f"{paths[0]}: the release build has dev-only QML loading: {found}", file=sys.stderr)
        return 1
    print(f"{paths[0]}: no dev-only QML loading")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
