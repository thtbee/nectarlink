# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""Reconnect times (H13): from an event (a Wi-Fi change, the PC waking, the
phone leaving Doze, a USB cable plugged back) to the first "connected" line
in the app's log, which the core writes once the peer is authenticated (the
Hello exchange, `register_session` in `node/shared/sessions.rs`), before any other request goes over the session.

Two steps, on the PC whose log is read:

    # At the moment of each event (see scripts/perf/README.md for the procedure):
    python scripts/perf/reconnect-times.py mark --markers <file> --event wifi-change

    # Afterwards:
    python scripts/perf/reconnect-times.py analyze --log <data-dir>/logs/nectarlink.log \\
        --markers <file> --out <dir> [--peer <short id>] [--windows-resume]

`mark` appends the current UTC time and the event name to the markers file.
`analyze` pairs every marker with the first "connected" line after it (and
before the next marker or --timeout), and reports, per event kind, the median,
range and worst time, how many cases took over 10 s, how many kept their
session (no drop, so no reconnect was needed) and how many never came back.

`--windows-resume` adds a `pc-resume` marker for every "back from sleep"
event in the Windows System log (Power-Troubleshooter, event 1) in the time
the log covers. `--start-pattern` turns log lines into markers instead (for
example `disconnected`). Timestamps without a zone are read as UTC unless
`--local-time` is given; `--offset-ms` shifts the markers (another device's clock).

Nothing here talks to a device or needs secrets. Writes `reconnect.csv` and
`reconnect.json` to --out.
"""

from __future__ import annotations

import argparse
import csv
import datetime as dt
import glob
import json
import math
import re
import statistics
import subprocess
import sys
from pathlib import Path

TIMESTAMP = re.compile(
    r"(\d{4}-\d\d-\d\d)[T ](\d\d:\d\d:\d\d(?:\.\d+)?)\s?(Z|[+-]\d\d:?\d\d)?"
)
# The line's target is the module that writes it: `nectarlink_core::node`
# before the node.rs split, `nectarlink_core::node::shared::sessions` since.
DEFAULT_END = r"nectarlink_core::node(?:::[a-z0-9_]+)*: connected(?![A-Za-z])"
DEFAULT_DROP = r"(?<![A-Za-z])disconnected(?![A-Za-z])|closing [\w -]*session|heartbeat timed out"


def parse_ts(text: str, local: bool) -> dt.datetime | None:
    m = TIMESTAMP.search(text)
    if not m:
        return None
    date, time, zone = m.groups()
    if "." in time:
        whole, frac = time.split(".")
        time = f"{whole}.{frac[:6]}"
    stamp = dt.datetime.fromisoformat(f"{date}T{time}")
    if zone in (None, ""):
        if local:
            return stamp.astimezone().astimezone(dt.timezone.utc)
        return stamp.replace(tzinfo=dt.timezone.utc)
    if zone == "Z":
        return stamp.replace(tzinfo=dt.timezone.utc)
    zone = zone.replace(":", "")
    offset = dt.timedelta(hours=int(zone[1:3]), minutes=int(zone[3:5]))
    return (stamp - offset if zone[0] == "+" else stamp + offset).replace(tzinfo=dt.timezone.utc)


def cmd_mark(args: argparse.Namespace) -> int:
    if not re.fullmatch(r"[A-Za-z0-9_.-]+", args.event):
        raise SystemExit("--event takes letters, digits, '-', '_' and '.' only")
    now = dt.datetime.now(dt.timezone.utc).isoformat(timespec="milliseconds").replace("+00:00", "Z")
    path = Path(args.markers)
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("a", encoding="utf-8") as f:
        f.write(f"{now} {args.event}\n")
    print(f"{now} {args.event}")
    return 0


def read_markers(path: Path, offset_ms: int) -> list[tuple[dt.datetime, str]]:
    out = []
    for line in path.read_text(encoding="utf-8").splitlines():
        parts = line.split()
        if len(parts) < 2:
            continue
        ts = parse_ts(parts[0], local=False)
        if ts:
            out.append((ts + dt.timedelta(milliseconds=offset_ms), parts[1]))
    return out


def windows_resumes(start: dt.datetime, end: dt.datetime) -> list[tuple[dt.datetime, str]]:
    """Wake-from-sleep times from the Windows System log, within [start, end]."""
    query = "*[System[Provider[@Name='Microsoft-Windows-Power-Troubleshooter'] and (EventID=1)]]"
    proc = subprocess.run(
        ["wevtutil", "qe", "System", f"/q:{query}", "/f:xml", "/c:500", "/rd:true"],
        capture_output=True, text=True, encoding="utf-8", errors="replace",
    )
    if proc.returncode != 0:
        print(f"warning: wevtutil failed: {proc.stderr.strip()}", file=sys.stderr)
        return []
    out = []
    for m in re.finditer(r"TimeCreated SystemTime='([^']+)'", proc.stdout):
        ts = parse_ts(m.group(1), local=False)
        if ts and start <= ts <= end:
            out.append((ts, "pc-resume"))
    return out


def summarize(times: list[float]) -> dict:
    if not times:
        return {"n": 0}
    s = sorted(times)
    out = {"n": len(s), "median_ms": round(statistics.median(s)), "min_ms": round(s[0]), "max_ms": round(s[-1])}
    if len(s) >= 100:
        out["p95_ms"] = round(s[math.ceil(0.95 * len(s)) - 1])
    return out


def cmd_analyze(args: argparse.Namespace) -> int:
    files = sorted({f for pattern in args.log for f in glob.glob(pattern)})
    if not files:
        raise SystemExit("no log files matched --log")
    end_re = re.compile(args.end_pattern)
    drop_re = re.compile(args.drop_pattern)
    start_re = re.compile(args.start_pattern) if args.start_pattern else None
    peer = args.peer

    ends: list[dt.datetime] = []
    drops: list[dt.datetime] = []
    auto: list[tuple[dt.datetime, str]] = []
    first = last = None
    for name in files:
        with open(name, encoding="utf-8", errors="replace") as f:
            for line in f:
                ts = parse_ts(line[:40], args.local_time)
                if ts is None:
                    continue
                first = ts if first is None or ts < first else first
                last = ts if last is None or ts > last else last
                if peer and peer not in line:
                    continue
                if drop_re.search(line):
                    drops.append(ts)
                elif end_re.search(line):
                    ends.append(ts)
                if start_re and start_re.search(line):
                    auto.append((ts, args.start_name))
    if first is None:
        raise SystemExit("no timestamped lines in the logs")
    ends.sort()
    drops.sort()

    markers: list[tuple[dt.datetime, str]] = []
    if args.markers:
        markers += read_markers(Path(args.markers), args.offset_ms)
    if args.windows_resume:
        markers += windows_resumes(first, last)
    markers += auto
    markers.sort()
    if not markers:
        raise SystemExit("no events: give --markers, --windows-resume or --start-pattern")

    timeout = dt.timedelta(seconds=args.timeout)
    rows = []
    for i, (at, kind) in enumerate(markers):
        limit = min(at + timeout, markers[i + 1][0] if i + 1 < len(markers) else at + timeout)
        end = next((e for e in ends if at <= e <= limit), None)
        dropped = any(at <= d <= (end or limit) for d in drops)
        if at > last or at < first:
            outcome, ms = "outside-log", None
        elif end is not None:
            outcome, ms = "reconnected", (end - at).total_seconds() * 1000
        elif not dropped:
            outcome, ms = "kept", None
        else:
            outcome, ms = "not-reconnected", None
        rows.append(
            {
                "event": kind,
                "at": at.isoformat(timespec="milliseconds"),
                "connected_at": end.isoformat(timespec="milliseconds") if end else "",
                "dropped": dropped,
                "outcome": outcome,
                "reconnect_ms": round(ms) if ms is not None else "",
            }
        )

    summary = {}
    for kind in sorted({r["event"] for r in rows}):
        mine = [r for r in rows if r["event"] == kind]
        times = [float(r["reconnect_ms"]) for r in mine if r["outcome"] == "reconnected"]
        summary[kind] = {
            **summarize(times),
            "events": len(mine),
            "over_10s": sum(1 for t in times if t > 10_000),
            "kept": sum(1 for r in mine if r["outcome"] == "kept"),
            "not_reconnected": sum(1 for r in mine if r["outcome"] == "not-reconnected"),
            "outside_log": sum(1 for r in mine if r["outcome"] == "outside-log"),
        }

    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    with (out / "reconnect.csv").open("w", newline="", encoding="utf-8") as f:
        w = csv.DictWriter(f, fieldnames=list(rows[0].keys()))
        w.writeheader()
        w.writerows(rows)
    result = {
        "logs": files,
        "log_span": [first.isoformat(timespec="seconds"), last.isoformat(timespec="seconds")],
        "end_pattern": args.end_pattern,
        "drop_pattern": args.drop_pattern,
        "peer": peer,
        "timeout_s": args.timeout,
        "summary": summary,
    }
    (out / "reconnect.json").write_text(json.dumps(result, indent=2), encoding="utf-8")
    for kind, s in summary.items():
        timing = (
            f"median {s['median_ms']} ms (range {s['min_ms']} to {s['max_ms']}"
            + (f", p95 {s['p95_ms']}" if "p95_ms" in s else "")
            + ")"
            if s["n"]
            else "no reconnects"
        )
        print(
            f"{kind}: {s['events']} events, {s['n']} reconnected, {timing}, over 10 s {s['over_10s']}, "
            f"kept {s['kept']}, not reconnected {s['not_reconnected']}, outside the log {s['outside_log']}"
        )
    return 0


def main() -> int:
    ap = argparse.ArgumentParser(description="Reconnect times from event markers and app logs (H13).")
    sub = ap.add_subparsers(dest="cmd", required=True)

    mark = sub.add_parser("mark", help="append an event marker (UTC now) to a markers file")
    mark.add_argument("--markers", required=True, help="markers file to append to")
    mark.add_argument(
        "--event", required=True, help="event kind: wifi-change, pc-resume, doze-exit, usb-replug or your own"
    )
    mark.set_defaults(func=cmd_mark)

    an = sub.add_parser("analyze", help="pair markers with the first connected line after each")
    an.add_argument("--log", action="append", required=True, help="log file or glob, repeatable")
    an.add_argument("--out", required=True, help="directory for reconnect.csv and reconnect.json")
    an.add_argument("--markers", help="markers file written by `mark`")
    an.add_argument("--windows-resume", action="store_true", help="add pc-resume events from the Windows System log")
    an.add_argument("--start-pattern", help="regex: log lines that are events themselves")
    an.add_argument("--start-name", default="log-event", help="event kind for --start-pattern lines")
    an.add_argument("--end-pattern", default=DEFAULT_END, help="regex for the reconnected line (default: connected)")
    an.add_argument("--drop-pattern", default=DEFAULT_DROP, help="regex for a session ending")
    an.add_argument("--peer", help="only lines containing this text (a peer's short id)")
    an.add_argument("--timeout", type=float, default=120, help="seconds to wait for a reconnect (default 120)")
    an.add_argument("--offset-ms", type=int, default=0, help="add this to every marker time")
    an.add_argument("--local-time", action="store_true", help="log times without a zone are local, not UTC")
    an.set_defaults(func=cmd_analyze)

    args = ap.parse_args()
    return args.func(args)


if __name__ == "__main__":
    sys.exit(main())
