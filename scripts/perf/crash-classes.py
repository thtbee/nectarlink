# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""Summarizes crash and hang classes (H14) from the crash issues the report
worker files (tools/report-worker): one issue per crash signature, titled
`[<Area>] Crash <sig>` and labelled `crash`, with a tally comment
("Reported from the app **N** times.") that the worker edits on each repeat.

    python scripts/perf/crash-classes.py --out <dir> [--days 30]

For each signature it reads, from the issue body, the crash line the app
wrote (`- <sig> <what> at <where> ... (version ..., ...)`), its frames and
cause, which device it came from, the versions, the report count, and any
"Same crash as #N" note, then ranks them. Where a top frame names a Kotlin
class or a source path, it maps it to a file in this checkout when one exists.

Read-only: it only runs `gh issue list`, signed in as whoever `gh` is. Needs
no secrets beyond that sign-in. Writes `crash-classes.json` and
`crash-classes.md` to --out.
"""

from __future__ import annotations

import argparse
import datetime as dt
import json
import re
import subprocess
import sys
from collections import defaultdict
from pathlib import Path

TALLY = re.compile(r"Reported from the app \*\*(\d+)\*\* times")
REPEAT = "Another report of this crash arrived"
SAME_AS = re.compile(r"(?:Same crash as|[Dd]uplicate of) #(\d+)")
SECTION = re.compile(r"^## Crashes on the (\w+)")
VERSION_TAIL = re.compile(r"\s*\(version ([^,)]+)[^)]*\)\s*$")
KOTLIN_FRAME = re.compile(r"\b(app\.nectarlink\.android(?:\.[A-Za-z_][\w]*)+?)\.([A-Z][\w]*)(?:\$[\w$]*)?\.[\w<>$]+(?::\d+)?")
SOURCE_PATH = re.compile(r"((?:[\w.-]+/)*[\w.-]+\.(?:rs|cpp|h|hpp|qml|kt)):(\d+)")


def gh_json(*args: str):
    proc = subprocess.run(["gh", *args], capture_output=True, text=True, encoding="utf-8", errors="replace")
    if proc.returncode != 0:
        raise SystemExit(f"gh {' '.join(args)} failed: {proc.stderr.strip()}")
    return json.loads(proc.stdout) if proc.stdout.strip() else []


def parse_time(s: str | None) -> dt.datetime | None:
    return dt.datetime.fromisoformat(s.replace("Z", "+00:00")) if s else None


def crash_entry(body: str, sig: str) -> dict:
    """The crash line for `sig` in a report body and the detail lines under it."""
    out: dict = {"what": None, "device": None, "versions": [], "frames": None, "cause": None, "thread": None}
    device = None
    lines = body.replace("\r\n", "\n").split("\n")
    for i, line in enumerate(lines):
        m = SECTION.match(line)
        if m:
            device = m.group(1)
            continue
        if not line.startswith(f"- {sig} "):
            continue
        text = line[len(f"- {sig} ") :]
        v = VERSION_TAIL.search(text)
        if v:
            out["versions"].append(v.group(1))
            text = text[: v.start()]
        if out["what"] is None:
            out["what"] = text.strip()
            out["device"] = device
            for sub in lines[i + 1 :]:
                if not sub.startswith("  - "):
                    break
                key, _, value = sub[4:].partition(": ")
                if key in ("frames", "cause", "thread") and out[key] is None:
                    out[key] = value.strip()
    return out


def kind_of(what: str | None) -> str:
    """The crash's kind: the words before " at " or the first colon."""
    if not what:
        return "unknown"
    head = re.split(r" at |: ", what, maxsplit=1)[0]
    return head.strip().lower()[:40] or "unknown"


def map_to_file(repo_root: Path | None, *texts: str | None) -> str | None:
    """A file in this checkout named by a frame, if there is one."""
    if repo_root is None:
        return None
    for text in texts:
        if not text:
            continue
        for m in KOTLIN_FRAME.finditer(text):
            package, cls = m.group(1), m.group(2)
            # Top-level Kotlin functions live in a `FooKt` class made from Foo.kt.
            for name in ([cls[:-2], cls] if cls.endswith("Kt") else [cls]):
                rel = Path("android/app/src/main/kotlin", *package.split("."), f"{name}.kt")
                if (repo_root / rel).is_file():
                    return rel.as_posix()
        for m in SOURCE_PATH.finditer(text):
            # Only paths in this repo; a dependency's file (tokio, zbus) maps to nothing.
            if (repo_root / m.group(1)).is_file():
                return f"{m.group(1)}:{m.group(2)}"
    return None


def repo_root_here() -> Path | None:
    proc = subprocess.run(["git", "rev-parse", "--show-toplevel"], capture_output=True, text=True)
    return Path(proc.stdout.strip()) if proc.returncode == 0 else None


def main() -> int:
    ap = argparse.ArgumentParser(description="Summarize crash signatures from crash issues (H14). Read-only.")
    ap.add_argument("--out", required=True, help="directory for crash-classes.json and crash-classes.md")
    ap.add_argument("--repo", help="owner/name (default: the repo gh sees here)")
    ap.add_argument("--days", type=int, default=30, help="window in days (default 30)")
    ap.add_argument("--label", default="crash", help="issue label (default: crash)")
    ap.add_argument(
        "--title-pattern",
        default=r"\bCrash ([0-9a-f]{12})\b",
        help="regex whose first group is the signature (default matches the report worker's titles)",
    )
    ap.add_argument("--limit", type=int, default=1000, help="most issues to read (default 1000)")
    ap.add_argument("--repo-root", help="checkout for mapping frames to files (default: this one)")
    args = ap.parse_args()

    now = dt.datetime.now(dt.timezone.utc)
    since = now - dt.timedelta(days=args.days)
    title_re = re.compile(args.title_pattern)
    repo_args = ["--repo", args.repo] if args.repo else []
    issues = gh_json(
        "issue", "list", *repo_args, "--label", args.label, "--state", "all", "--limit", str(args.limit),
        "--search", f"updated:>={since.date().isoformat()}",
        "--json", "number,title,state,createdAt,updatedAt,closedAt,labels,url,body,comments",
    )
    root = Path(args.repo_root) if args.repo_root else repo_root_here()

    rows = []
    for issue in issues:
        m = title_re.search(issue["title"])
        if not m:
            continue
        sig = m.group(1)
        entry = crash_entry(issue.get("body") or "", sig)
        tally, repeats_in_window, same_as = None, 0, None
        last_seen = parse_time(issue["createdAt"])
        for c in issue.get("comments") or []:
            body = c.get("body") or ""
            t = TALLY.search(body)
            if t:
                tally = int(t.group(1))
                # The tally comment is edited on every repeat. gh doesn't say when a
                # comment was edited, but the edit also dates the issue.
                edited = parse_time(issue.get("updatedAt") or c.get("createdAt"))
                if edited and (last_seen is None or edited > last_seen):
                    last_seen = edited
            if REPEAT in body:
                at = parse_time(c.get("createdAt"))
                if at and at >= since:
                    repeats_in_window += 1
                if at and (last_seen is None or at > last_seen):
                    last_seen = at
                entry["versions"] += [v.group(1) for line in body.splitlines() if (v := VERSION_TAIL.search(line))]
            s = SAME_AS.search(body)
            if s and same_as is None:
                same_as = int(s.group(1))
        created = parse_time(issue["createdAt"])
        area = next((lb["name"][5:] for lb in issue.get("labels", []) if lb["name"].startswith("area:")), None)
        rows.append(
            {
                "sig": sig,
                "issue": issue["number"],
                "url": issue["url"],
                "state": issue["state"].lower(),
                "area": area,
                "device": entry["device"],
                "kind": kind_of(entry["what"]),
                "what": entry["what"],
                "frames": entry["frames"],
                "cause": entry["cause"],
                "versions": sorted(set(entry["versions"])),
                "reports_total": tally or 1,
                "new_in_window": bool(created and created >= since),
                "detail_repeats_in_window": repeats_in_window,
                "first_seen": issue["createdAt"],
                "last_seen": last_seen.isoformat(timespec="seconds") if last_seen else None,
                "same_as": same_as,
                "file": map_to_file(root, entry["frames"], entry["what"], entry["cause"]),
            }
        )
    in_window = [r for r in rows if r["last_seen"] and parse_time(r["last_seen"]) >= since]

    sigs: dict[str, dict] = {}
    for r in sorted(in_window, key=lambda r: r["first_seen"]):
        g = sigs.get(r["sig"])
        if g is None:
            g = sigs[r["sig"]] = {
                **{k: r[k] for k in ("sig", "area", "device", "kind", "what", "frames", "cause", "file")},
                "issues": [], "open_issues": [], "versions": set(), "reports_total": 0,
                "reports_in_window_lower_bound": 0, "first_seen": r["first_seen"], "last_seen": r["last_seen"],
                "same_as": set(),
            }
        g["issues"].append(r["issue"])
        if r["state"] == "open":
            g["open_issues"].append(r["issue"])
        g["versions"].update(r["versions"])
        g["reports_total"] += r["reports_total"]
        g["reports_in_window_lower_bound"] += (1 if r["new_in_window"] else 0) + r["detail_repeats_in_window"]
        g["last_seen"] = max(g["last_seen"], r["last_seen"])
        # The newest issue's text, which has the newest details.
        for k in ("what", "frames", "cause", "file"):
            g[k] = r[k] or g[k]
        if r["same_as"]:
            g["same_as"].add(r["same_as"])

    # Signatures marked "Same crash as #N" join the signature that owns issue N.
    owner = {i: g["sig"] for g in sigs.values() for i in g["issues"]}
    parent = {sig: sig for sig in sigs}

    def find(x: str) -> str:
        while parent[x] != x:
            parent[x] = parent[parent[x]]
            x = parent[x]
        return x

    for g in sigs.values():
        for n in g["same_as"]:
            if n in owner and owner[n] in parent:
                parent[find(g["sig"])] = find(owner[n])
    classes: dict[str, dict] = {}
    for g in sigs.values():
        root = find(g["sig"])
        c = classes.setdefault(root, {"class": root, "sigs": [], "reports_total": 0, "open": False})
        c["sigs"].append(g["sig"])
        c["reports_total"] += g["reports_total"]
        c["open"] = c["open"] or bool(g["open_issues"])
    signatures = []
    for g in sigs.values():
        g["versions"] = sorted(g["versions"])
        g["same_as"] = sorted(g["same_as"])
        g["class"] = find(g["sig"])
        signatures.append(g)
    signatures.sort(key=lambda g: (-g["reports_total"], g["first_seen"]))
    kinds: dict[str, int] = defaultdict(int)
    for g in signatures:
        kinds[f"{g['device'] or '?'}: {g['kind']}"] += g["reports_total"]

    result = {
        "generated_at": now.isoformat(timespec="seconds"),
        "window_days": args.days,
        "since": since.isoformat(timespec="seconds"),
        "issues_read": len(issues),
        "issues_in_window": len(in_window),
        "signatures_in_window": len(signatures),
        "reports_in_window_lower_bound": sum(g["reports_in_window_lower_bound"] for g in signatures),
        "kinds": dict(sorted(kinds.items(), key=lambda kv: -kv[1])),
        "classes": sorted(classes.values(), key=lambda c: -c["reports_total"]),
        "signatures": signatures,
    }
    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    (out / "crash-classes.json").write_text(json.dumps(result, indent=2), encoding="utf-8")
    md = render(result)
    (out / "crash-classes.md").write_text(md, encoding="utf-8")
    print(md)
    return 0


def render(r: dict) -> str:
    lines = [
        f"# Crash classes, last {r['window_days']} days (since {r['since'][:10]})",
        "",
        f"- {r['signatures_in_window']} signatures in {r['issues_in_window']} issues seen in the window "
        f"({r['issues_read']} crash issues read)",
        f"- At least {r['reports_in_window_lower_bound']} reports arrived in the window "
        "(new issues plus repeats with new details; plain repeats only raise the all-time tally)",
        "- By device and kind (all-time reports): " + ", ".join(f"{k} {v}" for k, v in r["kinds"].items()),
        "",
        "| # | Sig | Issues | Open | Device | Kind | Reports (all time) | In window (at least) | Last seen | File | What |",
        "| --: | :-- | :-- | :-- | :-- | :-- | --: | --: | :-- | :-- | :-- |",
    ]
    for i, s in enumerate(r["signatures"], 1):
        what = (s["what"] or "").replace("|", "\\|")[:90]
        same = f" (class {s['class']})" if s["class"] != s["sig"] else ""
        issues = ", ".join(f"#{n}" for n in s["issues"])
        lines.append(
            f"| {i} | {s['sig']}{same} | {issues} | {'yes' if s['open_issues'] else 'no'} | {s['device'] or '?'} | "
            f"{s['kind']} | {s['reports_total']} | {s['reports_in_window_lower_bound']} | {(s['last_seen'] or '')[:10]} | "
            f"{s['file'] or ''} | {what} |"
        )
    return "\n".join(lines) + "\n"


if __name__ == "__main__":
    sys.exit(main())
