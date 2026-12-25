#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Names the screen tests that failed only because the simulator lost the app.

    python3 ios/scripts/lost-apps.py <ui-tests.log>

About twenty minutes after its start the simulator is busy with itself for a while (wallpapers,
widgets), and then an app sometimes neither starts nor stops. The test program says so in words
of its own, before the test looked at anything. Those tests are worth a second try, and no
others: this prints them, one per line, only when every test that failed did so for this reason.
Otherwise it prints nothing and ends with 1.
"""

import re
import sys

LOST = re.compile(
    r"Failed to terminate app\.nectarlink:\d+"
    r"|Application 'app\.nectarlink' does not have a process ID"
    r"|Failed to get background assertion for target app with pid \d+"
)
ENDED = re.compile(r"^Test Case '-\[(\w+)\.(\w+) (\w+)\]' (passed|failed)")
ERROR = re.compile(r"error: -\[(\w+)\.(\w+) (\w+)\] : (.*)")


def lost(lines):
    """The tests to try again. None when something else went wrong too."""
    errors, failed = {}, []
    for line in lines:
        if match := ERROR.search(line):
            errors.setdefault(match.groups()[:3], []).append(match[4])
        elif (match := ENDED.match(line)) and match[4] == "failed":
            failed.append(match.groups()[:3])
    if not failed or set(errors) - set(failed):
        return None
    if not all(errors.get(test) and all(LOST.search(text) for text in errors[test]) for test in failed):
        return None
    return ["/".join(test) for test in failed]


def main(argv):
    if len(argv) != 2:
        sys.exit(__doc__)
    with open(argv[1], encoding="utf-8", errors="replace") as log:
        found = lost(log)
    if found is None:
        sys.exit(1)
    print("\n".join(found))


if __name__ == "__main__":
    main(sys.argv)
