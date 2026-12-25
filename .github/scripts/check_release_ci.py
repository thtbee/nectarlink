# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""Stable releases need a green CI run on main that built the tagged commit.

The run is the push's or one started by hand: main only runs the newest
waiting push, so a commit in between may have no run of its own.
"""

import sys

from ci_runs import main_runs, passing_jobs

# Docs-only pushes can be green, including successful Core, QML and Linux stubs.
BUILDS = {
    "Windows app (x64) checks",
    "Windows app (x64)",
    "Windows app (ARM64 cross build)",
    "QML tests",
    "macOS app (release build)",
    "Linux app (x64, release build)",
    "Linux app (arm64, release build)",
    "Android app",
    # The Play build's lint and both its bundles.
    "Android store builds",
}


def check(commit):
    # A cancelled run says nothing about the commit; the newest other one does.
    runs = [r for r in main_runs(f"head_sha={commit}") if r["conclusion"] != "cancelled"]
    if not runs:
        raise SystemExit(f"No CI run on main for {commit}; start CI by hand on main while it's the newest commit")
    run = runs[0]
    if (run["head_sha"], run["conclusion"]) != (commit, "success"):
        raise SystemExit(f"CI on main must pass for {commit} before release")
    missing = BUILDS - passing_jobs(run)
    if missing:
        raise SystemExit(f"CI run {run['id']} lacks successful builds: {', '.join(sorted(missing))}")
    print(f"Verified main CI run {run['id']} for {commit}")


if __name__ == "__main__":
    check(sys.argv[1])
