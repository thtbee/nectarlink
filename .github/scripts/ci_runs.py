# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""Which commits on main CI has passed.

  ci_runs.py passed   the newest commit with a passing run
  ci_runs.py built    the newest commit whose passing run built the apps

Both print the commit, or nothing when there's none. A push that only changes
docs passes without building anything, so the two can differ. Only pushes and
manual runs on main count: a fork's branch can be called main too. Needs
GH_TOKEN and GITHUB_REPOSITORY.
"""

import json
import os
import subprocess
import sys

EVENTS = ("push", "workflow_dispatch")
# Runs only when there's something to build, unlike the jobs with a stand-in.
BUILD_JOB = "Windows app (x64)"


def api(path):
    endpoint = f"repos/{os.environ['GITHUB_REPOSITORY']}/actions/{path}"
    return json.loads(subprocess.check_output(["gh", "api", endpoint]))


def main_runs(query):
    """CI's runs on main that match `query`, the newest first."""
    runs = []
    for event in EVENTS:
        found = api(f"workflows/ci.yml/runs?branch=main&event={event}&per_page=50&{query}")["workflow_runs"]
        runs += [r for r in found if r["event"] == event and r["head_branch"] == "main"]
    return sorted(runs, key=lambda r: r["id"], reverse=True)


def passing_jobs(run):
    """The names of the jobs that passed in `run`."""
    jobs = api(f"runs/{run['id']}/jobs?per_page=100")["jobs"]
    return {job["name"] for job in jobs if job["conclusion"] == "success"}


def last(what):
    for run in main_runs("status=success"):
        if what == "passed" or BUILD_JOB in passing_jobs(run):
            return run["head_sha"]
    return ""


if __name__ == "__main__":
    if len(sys.argv) != 2 or sys.argv[1] not in ("passed", "built"):
        raise SystemExit(f"usage: {sys.argv[0]} passed|built")
    print(last(sys.argv[1]))
