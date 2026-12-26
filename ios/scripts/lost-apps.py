#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""Names the screen tests that failed only because the simulator lost the app, or its iOS.

    python3 ios/scripts/lost-apps.py <ui-tests.log> [<target>/<class>/<test> ...]

About twenty minutes after its start the simulator is busy with itself for a while (wallpapers,
widgets), and then an app sometimes neither starts nor stops. The test program says so in words
of its own, before the test looked at anything. Those tests are worth a second try, and no
others: this prints them, one per line, only when every test that failed did so for this reason.
Otherwise it prints nothing and ends with 1.

A downloaded iOS can also be gone for a moment, in the middle of the tests (ios-26.yml). The test
that runs then never ends, and sometimes none after it starts. Or a simulator that has just
started is so busy that the test program gives up before the first test. Given the tests that
were asked for, those are named too.
"""

import re
import sys

LOST = re.compile(
    r"Failed to terminate app\.nectarlink:\d+"
    r"|Application 'app\.nectarlink' does not have a process ID"
    r"|Failed to get background assertion for target app with pid \d+"
    # Xcode never got as far as starting it.
    r"|Failed to launch <.*app\.nectarlink.*> via Xcode: Timed out while launching application via Xcode"
)
NO_SYSTEM = re.compile(
    r"cannot determine the runtime bundle|runtime=\{ [\w.-]+: \(null\) \}"
    r"|test runner failed to initialize for UI testing"
)
ENDED = re.compile(r"^Test Case '-\[(\w+)\.(\w+) (\w+)\]' (passed|failed)")
ERROR = re.compile(r"error: -\[(\w+)\.(\w+) (\w+)\] : (.*)")


def lost(lines, asked=()):
    """The tests to try again. None when something else went wrong too."""
    errors, failed, ended, no_system = {}, [], set(), False
    for line in lines:
        if match := ERROR.search(line):
            errors.setdefault(match.groups()[:3], []).append(match[4])
        elif match := ENDED.match(line):
            ended.add(match.groups()[:3])
            if match[4] == "failed":
                failed.append(match.groups()[:3])
        elif NO_SYSTEM.search(line):
            no_system = True
    cut_off = [test for test in asked if tuple(test.split("/")) not in ended] if no_system else []
    if not (failed or cut_off) or set(errors) - set(failed):
        return None
    if not all(errors.get(test) and all(LOST.search(text) for text in errors[test]) for test in failed):
        return None
    return ["/".join(test) for test in failed] + cut_off


def main(argv):
    if len(argv) < 2:
        sys.exit(__doc__)
    with open(argv[1], encoding="utf-8", errors="replace") as log:
        found = lost(log, argv[2:])
    if found is None:
        sys.exit(1)
    print("\n".join(found))


if __name__ == "__main__":
    main(sys.argv)
