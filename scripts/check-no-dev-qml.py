#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""Checks that release builds of the desktop app have no debug-only code.

Loading the app's QML from a folder (--qml-from, NECTARLINK_QML_FROM) and
stopping the core on purpose (--stop-core-after), and on Linux killing it between
two steps (scripts/keyring-drill.py), exist only in debug builds. This scans the
built executable for the strings that code carries and fails if a release build
has any of them. With
--expect-present it checks a debug build has all of them, so the scan is
known to find them. Give it several executables (a universal macOS build has
one per architecture) and it checks each.

    python3 scripts/check-no-dev-qml.py target/release/nectarlink-desktop.exe
    python3 scripts/check-no-dev-qml.py --expect-present target/debug/nectarlink-desktop.exe
"""

import sys

MARKERS = [b"--qml-from", b"NECTARLINK_QML_FROM", b"DevQmlUrlInterceptor", b"dev-qml: ", b"--stop-core-after"]
# Linux only: the drill that kills the app between the steps of moving its key.
LINUX_MARKERS = [b"NECTARLINK_KILL_AT", b"NECTARLINK_BOOT_ID"]


def main(argv: list[str]) -> int:
    expect_present = "--expect-present" in argv
    paths = [a for a in argv if a != "--expect-present"]
    if not paths:
        print(__doc__, file=sys.stderr)
        return 2
    failed = 0
    for path in paths:
        failed |= check(path, expect_present)
    return failed


def check(path: str, expect_present: bool) -> int:
    data = open(path, "rb").read()
    found = [m.decode() for m in MARKERS + LINUX_MARKERS if m in data]
    if expect_present:
        missing = [m.decode() for m in MARKERS if m not in data]
        if missing:
            print(f"{path}: the debug build lacks {missing}", file=sys.stderr)
            return 1
        print(f"{path}: has the debug-only code, as a debug build should")
        return 0
    if found:
        print(f"{path}: the release build has debug-only code: {found}", file=sys.stderr)
        return 1
    print(f"{path}: no debug-only code")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
