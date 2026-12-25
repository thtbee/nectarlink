# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""Finds flaky CI jobs and tests (H15): jobs that failed and then passed on
the same commit, either in a re-run of the same workflow run or in another
run of the same workflow for the same commit. Also records how long green
runs and their jobs take, for the CI critical path.

    python scripts/perf/ci-flakes.py --out <dir> [--workflow ci.yml] [--limit 50]

Read-only: it only calls `gh run list` and `gh api` GET endpoints, with
whatever `gh` is signed in as. Needs no secrets beyond that sign-in. Writes
`ci-flakes.json` (everything) and `ci-flakes.md` (the summary) to --out.

By default it looks at the `CI` workflow only: on `main`, most runs are the
comment guard and Canary, which say nothing about flaky tests.
"""

from __future__ import annotations

import argparse
import concurrent.futures
import datetime as dt
import json
import re
import statistics
import subprocess
import sys
from collections import defaultdict
from pathlib import Path


def gh(*args: str, check: bool = True) -> str:
    """Runs gh and returns its stdout."""
    proc = subprocess.run(
        ["gh", *args], capture_output=True, text=True, encoding="utf-8", errors="replace"
    )
    if check and proc.returncode != 0:
        raise RuntimeError(f"gh {' '.join(args)} failed: {proc.stderr.strip()}")
    return proc.stdout if proc.returncode == 0 else ""


def gh_json(*args: str):
    out = gh(*args)
    return json.loads(out) if out.strip() else None


def default_repo() -> str:
    return gh("repo", "view", "--json", "nameWithOwner", "-q", ".nameWithOwner").strip()


def parse_time(s: str | None) -> dt.datetime | None:
    if not s:
        return None
    return dt.datetime.fromisoformat(s.replace("Z", "+00:00"))


def seconds(start: str | None, end: str | None) -> float | None:
    a, b = parse_time(start), parse_time(end)
    if a is None or b is None:
        return None
    return max(0.0, (b - a).total_seconds())


def attempt_jobs(repo: str, run_id: int, attempt: int) -> list[dict]:
    """Every job of one attempt of a run (paginated)."""
    out = gh(
        "api",
        "--paginate",
        f"repos/{repo}/actions/runs/{run_id}/attempts/{attempt}/jobs?per_page=100",
        "-q",
        ".jobs[] | {id, name, conclusion, status, started_at, completed_at, run_attempt}",
    )
    jobs = []
    for line in out.splitlines():
        line = line.strip()
        if line:
            jobs.append(json.loads(line))
    return jobs


# Failing test names in a job log. GitHub prefixes every line with a timestamp.
TEST_PATTERNS = [
    # cargo test / libtest
    re.compile(r"^test (\S+) \.\.\. FAILED\b"),
    # cargo nextest
    re.compile(r"^\s*FAIL \[\s*[\d.]+s\] (\S+ \S+)"),
    # Gradle
    re.compile(r"^(\S+) > (.+?) FAILED\s*$"),
    # Qt Quick Test
    re.compile(r"^FAIL!\s+:\s+(\S+)"),
]
LOG_PREFIX = re.compile(r"^\d{4}-\d\d-\d\dT[\d:.]+Z ")
ANSI = re.compile(r"\x1b\[[0-9;?]*[A-Za-z]")


def job_log(repo: str, job_id: int) -> str:
    """A job's log text, or "" if GitHub no longer has it."""
    path = f"repos/{repo}/actions/jobs/{job_id}/logs"
    # Logs carry colour codes, which newer gh refuses to print without this flag.
    proc = subprocess.run(
        ["gh", "api", "--allow-escape-sequences", path],
        capture_output=True, text=True, encoding="utf-8", errors="replace",
    )
    if proc.returncode != 0 and "unknown flag" in proc.stderr:
        proc = subprocess.run(
            ["gh", "api", path], capture_output=True, text=True, encoding="utf-8", errors="replace"
        )
    return proc.stdout if proc.returncode == 0 else ""


def log_findings(repo: str, job_id: int) -> dict | None:
    """The failed test names and the first error line in a job's log, or
    None if GitHub no longer has the log. A job with an error but no test
    names usually failed on infrastructure (a download, the network)."""
    log = job_log(repo, job_id)
    if not log:
        return None
    tests: list[str] = []
    first_error = None
    for raw in log.splitlines():
        line = LOG_PREFIX.sub("", ANSI.sub("", raw))
        if first_error is None and line.startswith("##[error]"):
            first_error = line[len("##[error]") :].strip()[:200]
        for pat in TEST_PATTERNS:
            m = pat.match(line)
            if m:
                name = " > ".join(g for g in m.groups() if g)
                if name not in tests:
                    tests.append(name)
                break
    return {"tests": tests, "first_error": first_error}


def median_range(values: list[float]) -> dict:
    if not values:
        return {"n": 0}
    return {
        "n": len(values),
        "median": round(statistics.median(values), 1),
        "min": round(min(values), 1),
        "max": round(max(values), 1),
    }


def main() -> int:
    ap = argparse.ArgumentParser(
        description="Find failed-then-passed CI jobs and tests over recent runs (H15). Read-only.",
    )
    ap.add_argument("--out", required=True, help="directory for ci-flakes.json and ci-flakes.md")
    ap.add_argument("--repo", help="owner/name (default: the repo gh sees here)")
    ap.add_argument("--branch", default="main")
    ap.add_argument(
        "--workflow",
        action="append",
        help="workflow file or name, repeatable (default: ci.yml); 'all' for every workflow",
    )
    ap.add_argument("--limit", type=int, default=50, help="runs per workflow (default 50)")
    ap.add_argument("--no-logs", action="store_true", help="don't read failed job logs for test names")
    ap.add_argument("--max-logs", type=int, default=40, help="most failed job logs to read (default 40)")
    ap.add_argument("--green-runs", type=int, default=10, help="green runs for durations (default 10)")
    args = ap.parse_args()

    repo = args.repo or default_repo()
    workflows = args.workflow or ["ci.yml"]
    fields = "databaseId,workflowName,headSha,conclusion,attempt,event,status,createdAt,updatedAt,url,displayTitle"
    runs: list[dict] = []
    for wf in workflows:
        cmd = ["run", "list", "--repo", repo, "--branch", args.branch, "--limit", str(args.limit), "--json", fields]
        if wf != "all":
            cmd += ["--workflow", wf]
        runs += gh_json(*cmd) or []
    finished = [r for r in runs if r.get("status") == "completed"]

    # Every attempt's jobs.
    tasks = [(r, a) for r in finished for a in range(1, int(r.get("attempt") or 1) + 1)]
    jobs_by_attempt: dict[tuple[int, int], list[dict]] = {}
    with concurrent.futures.ThreadPoolExecutor(max_workers=6) as pool:
        futures = {pool.submit(attempt_jobs, repo, r["databaseId"], a): (r["databaseId"], a) for r, a in tasks}
        for fut in concurrent.futures.as_completed(futures):
            key = futures[fut]
            try:
                jobs_by_attempt[key] = fut.result()
            except RuntimeError as e:
                print(f"warning: {e}", file=sys.stderr)
                jobs_by_attempt[key] = []

    flakes: list[dict] = []
    failed_runs: list[dict] = []
    # (a) Failed in an attempt, passed in a later attempt of the same run.
    for r in finished:
        attempts = int(r.get("attempt") or 1)
        outcome: dict[str, list[tuple[int, str, int]]] = defaultdict(list)
        for a in range(1, attempts + 1):
            for j in jobs_by_attempt.get((r["databaseId"], a), []):
                outcome[j["name"]].append((a, j.get("conclusion") or "", j["id"]))
        for name, seq in outcome.items():
            seq.sort()
            for i, (a, concl, job_id) in enumerate(seq):
                if concl == "failure" and any(c == "success" for _, c, _ in seq[i + 1 :]):
                    flakes.append(
                        {
                            "kind": "rerun-passed",
                            "workflow": r["workflowName"],
                            "run": r["databaseId"],
                            "url": r["url"],
                            "sha": r["headSha"][:9],
                            "job": name,
                            "failed_attempt": a,
                            "failed_job_id": job_id,
                        }
                    )
        final = jobs_by_attempt.get((r["databaseId"], attempts), [])
        if r.get("conclusion") == "failure":
            failed_runs.append(
                {
                    "workflow": r["workflowName"],
                    "run": r["databaseId"],
                    "url": r["url"],
                    "sha": r["headSha"][:9],
                    "title": r.get("displayTitle", ""),
                    "failed_jobs": [{"job": j["name"], "job_id": j["id"]} for j in final if j.get("conclusion") == "failure"],
                }
            )

    # (b) Failed in one run, passed in another run of the same workflow and commit.
    by_sha: dict[tuple[str, str], list[dict]] = defaultdict(list)
    for r in finished:
        by_sha[(r["workflowName"], r["headSha"])].append(r)
    for (wf, sha), group in by_sha.items():
        if len(group) < 2:
            continue
        results: dict[str, list[tuple[str, int, int]]] = defaultdict(list)
        for r in group:
            last = jobs_by_attempt.get((r["databaseId"], int(r.get("attempt") or 1)), [])
            for j in last:
                results[j["name"]].append((j.get("conclusion") or "", r["databaseId"], j["id"]))
        for name, seq in results.items():
            fails = [s for s in seq if s[0] == "failure"]
            if fails and any(s[0] == "success" for s in seq):
                for _, run_id, job_id in fails:
                    flakes.append(
                        {
                            "kind": "same-commit-passed",
                            "workflow": wf,
                            "run": run_id,
                            "url": f"https://github.com/{repo}/actions/runs/{run_id}",
                            "sha": sha[:9],
                            "job": name,
                            "failed_attempt": None,
                            "failed_job_id": job_id,
                        }
                    )

    # Test names from the failed jobs' logs, flakes first.
    if not args.no_logs:
        wanted = [f["failed_job_id"] for f in flakes] + [
            j["job_id"] for fr in failed_runs for j in fr["failed_jobs"]
        ]
        seen: dict[int, dict | None] = {}
        for job_id in wanted:
            if job_id in seen or len(seen) >= args.max_logs:
                continue
            seen[job_id] = log_findings(repo, job_id)
        for item in flakes + [j for fr in failed_runs for j in fr["failed_jobs"]]:
            found = seen.get(item.get("failed_job_id", item.get("job_id")))
            item["tests"] = found["tests"] if found else None
            item["first_error"] = found["first_error"] if found else None

    # Durations of green runs (wall time from creation to last update) and their jobs.
    green = [r for r in finished if r.get("conclusion") == "success"][: args.green_runs]
    run_secs = [s for r in green if (s := seconds(r.get("createdAt"), r.get("updatedAt"))) is not None]
    job_secs: dict[str, list[float]] = defaultdict(list)
    for r in green:
        for j in jobs_by_attempt.get((r["databaseId"], int(r.get("attempt") or 1)), []):
            if j.get("conclusion") == "success":
                s = seconds(j.get("started_at"), j.get("completed_at"))
                if s is not None:
                    job_secs[j["name"]].append(s)
    jobs_summary = sorted(
        ({"job": k, **median_range(v)} for k, v in job_secs.items()),
        key=lambda x: -x.get("median", 0),
    )

    # Jobs that flaked, counted.
    flaky_jobs: dict[str, int] = defaultdict(int)
    flaky_tests: dict[str, int] = defaultdict(int)
    for f in flakes:
        flaky_jobs[f["job"]] += 1
        for t in f.get("tests") or []:
            flaky_tests[t] += 1

    result = {
        "generated_at": dt.datetime.now(dt.timezone.utc).isoformat(timespec="seconds"),
        "repo": repo,
        "branch": args.branch,
        "workflows": workflows,
        "runs_listed": len(runs),
        "runs_finished": len(finished),
        "oldest_run": min((r["createdAt"] for r in runs), default=None),
        "newest_run": max((r["createdAt"] for r in runs), default=None),
        "reruns": sum(1 for r in finished if int(r.get("attempt") or 1) > 1),
        "flakes": flakes,
        "flaky_jobs": dict(sorted(flaky_jobs.items(), key=lambda kv: -kv[1])),
        "flaky_tests": dict(sorted(flaky_tests.items(), key=lambda kv: -kv[1])),
        "failed_runs": failed_runs,
        "green_run_wall_secs": median_range(run_secs),
        "green_job_secs": jobs_summary,
    }

    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    (out / "ci-flakes.json").write_text(json.dumps(result, indent=2), encoding="utf-8")
    md = render(result)
    (out / "ci-flakes.md").write_text(md, encoding="utf-8")
    print(md)
    return 0


def describe(tests: list[str] | None, first_error: str | None) -> str:
    """Failed tests, else the first error line, for the summary."""
    if tests:
        return ", ".join(tests)
    if tests is None:
        return "(log not read or gone)"
    return f"no failed test; first error: {first_error}" if first_error else "no failed test or error line"


def render(r: dict) -> str:
    lines = [
        f"# CI flakes: {r['repo']} `{r['branch']}` ({', '.join(r['workflows'])})",
        "",
        f"- Runs: {r['runs_finished']} finished of {r['runs_listed']} listed, "
        f"{r['oldest_run']} to {r['newest_run']}; {r['reruns']} re-run at least once",
        f"- Failed then passed (same commit): {len(r['flakes'])} job failure(s)",
        f"- Runs that ended failed: {len(r['failed_runs'])}",
        "",
        "## Failed then passed",
        "",
    ]
    if not r["flakes"]:
        lines.append("None.")
    for f in r["flakes"]:
        tests = f.get("tests")
        names = describe(tests, f.get("first_error"))
        where = f"attempt {f['failed_attempt']}" if f["failed_attempt"] else "another run"
        lines.append(f"- `{f['job']}` in run {f['run']} ({f['sha']}, failed in {where}, {f['kind']}): {names}")
    lines += ["", "## Runs that ended failed", ""]
    if not r["failed_runs"]:
        lines.append("None.")
    for fr in r["failed_runs"]:
        jobs = "; ".join(f"`{j['job']}`: {describe(j.get('tests'), j.get('first_error'))}" for j in fr["failed_jobs"])
        lines.append(f"- run {fr['run']} ({fr['sha']}, {fr['title'][:60]}): {jobs or 'no failed job listed'}")
    g = r["green_run_wall_secs"]
    lines += ["", "## Green run time", ""]
    if g.get("n"):
        lines.append(
            f"- Whole run, creation to finish: median {g['median'] / 60:.1f} min "
            f"(range {g['min'] / 60:.1f} to {g['max'] / 60:.1f}, n={g['n']})"
        )
    lines += ["", "| Job | median s | min | max | n |", "| :-- | --: | --: | --: | --: |"]
    for j in r["green_job_secs"][:25]:
        lines.append(f"| {j['job']} | {j['median']} | {j['min']} | {j['max']} | {j['n']} |")
    return "\n".join(lines) + "\n"


if __name__ == "__main__":
    sys.exit(main())
