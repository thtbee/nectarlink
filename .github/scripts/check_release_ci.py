# SPDX-License-Identifier: GPL-3.0-or-later
"""Stable releases need a green main push that built the tagged commit."""

import json
import os
import subprocess
import sys

# Docs-only pushes can be green, including successful Core and Linux stubs.
BUILDS = {
    "Windows app (x64) checks",
    "Windows app (x64)",
    "Windows app (ARM64 cross build)",
    "macOS app (release build)",
    "Linux app (x64, release build)",
    "Linux app (arm64, release build)",
    "Android app",
}


def api(path):
    endpoint = f"repos/{os.environ['GITHUB_REPOSITORY']}/actions/{path}"
    return json.loads(subprocess.check_output(["gh", "api", endpoint]))


def check(commit):
    runs = api(f"workflows/ci.yml/runs?branch=main&event=push&head_sha={commit}&per_page=1")["workflow_runs"]
    if not runs:
        raise SystemExit(f"No CI push on main for {commit}")
    run = runs[0]
    if (run["head_sha"], run["head_branch"], run["event"], run["conclusion"]) != (commit, "main", "push", "success"):
        raise SystemExit(f"CI on main must pass for {commit} before release")
    jobs = api(f"runs/{run['id']}/jobs?per_page=100")["jobs"]
    missing = BUILDS - {job["name"] for job in jobs if job["conclusion"] == "success"}
    if missing:
        raise SystemExit(f"CI run {run['id']} lacks successful builds: {', '.join(sorted(missing))}")
    print(f"Verified main CI run {run['id']} for {commit}")


if __name__ == "__main__":
    check(sys.argv[1])
