#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""The size of each binary in the latest release and the latest Nightly,
next to the one before it, for the weekly workflow.

    gh api "repos/OWNER/REPO/releases?per_page=100" > releases.json
    release_sizes.py releases.json

Writes a table per channel to the job summary ($GITHUB_STEP_SUMMARY, or
stdout without it) and a `::warning::` for every binary that grew by more
than 2%. The sizes are the release assets' own, as GitHub lists them: nothing
is downloaded. A binary is matched to the one before it by its name with the
version taken out (`Nectarlink-0.1.7-x64-setup.exe` is `Nectarlink-{version}-x64-setup.exe`).
Exits 0 either way: the warnings are the alert.
"""

import json
import os
import re
import sys

LIMIT = 0.02
BINARY = re.compile(r"\.(exe|dmg|deb|rpm|AppImage|tar\.gz|tar\.xz|apk)$")
NIGHTLY = re.compile(r"^v\d+\.\d+\.\d+-nightly\.\d+$")


def sizes(release):
    """{asset name with `{version}` for the version: size} of a release's binaries."""
    version = release["tag_name"].removeprefix("v")
    return {
        asset["name"].replace(version, "{version}"): asset["size"]
        for asset in release.get("assets", [])
        if BINARY.search(asset["name"])
    }


def latest_two(releases, channel):
    """The newest published release of `channel` ("release" or "nightly") and
    the one before it (None when there's no such one)."""
    if channel == "release":
        picked = [r for r in releases if not r.get("prerelease")]
    else:
        picked = [r for r in releases if r.get("prerelease") and NIGHTLY.match(r["tag_name"])]
    picked = sorted(
        (r for r in picked if not r.get("draft") and r.get("published_at")),
        key=lambda r: r["published_at"],
        reverse=True,
    )
    return (picked + [None, None])[:2]


def compare(before, after, limit=LIMIT):
    """One row per binary in either release: (name, size before, size after,
    change as a fraction, whether it grew by more than `limit`). A binary in
    only one of them has None for the other size and the change."""
    rows = []
    for name in sorted(before.keys() | after.keys()):
        old, new = before.get(name), after.get(name)
        change = (new - old) / old if old and new is not None else None
        rows.append((name, old, new, change, change is not None and change > limit))
    return rows


def mib(size):
    return "" if size is None else f"{size / (1024 * 1024):.1f} MiB"


def table(title, older, newer, rows):
    lines = [f"### {title}: {newer['tag_name']} against {older['tag_name']}", ""]
    lines += ["| Binary | Before | After | Change |", "| :-- | --: | --: | --: |"]
    for name, old, new, change, alert in rows:
        if change is None:
            shown = "new" if old is None else "gone"
        else:
            shown = f"{change:+.1%}" + (" ⚠️" if alert else "")
        lines.append(f"| `{name}` | {mib(old)} | {mib(new)} | {shown} |")
    return lines + [""]


def report(releases, limit=LIMIT):
    """(summary lines, warning lines) for both channels."""
    summary, warnings = [], []
    for channel, title in (("release", "Release"), ("nightly", "Nightly")):
        newer, older = latest_two(releases, channel)
        if newer is None or older is None:
            summary += [f"### {title}", "", "Fewer than two published, nothing to compare.", ""]
            continue
        rows = compare(sizes(older), sizes(newer), limit)
        summary += table(title, older, newer, rows)
        for name, old, new, change, alert in rows:
            if alert:
                warnings.append(
                    f"::warning title={title} binary size::{name} grew {change:+.1%} "
                    f"from {older['tag_name']} to {newer['tag_name']} ({old} to {new} bytes)"
                )
    return summary, warnings


def main(argv):
    if len(argv) != 2:
        print(__doc__, file=sys.stderr)
        return 2
    with open(argv[1], encoding="utf-8") as f:
        releases = json.load(f)
    summary, warnings = report(releases)
    text = "\n".join(summary) + "\n"
    path = os.environ.get("GITHUB_STEP_SUMMARY")
    if path:
        with open(path, "a", encoding="utf-8") as f:
            f.write(text)
    else:
        sys.stdout.write(text)
    for line in warnings:
        print(line)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
