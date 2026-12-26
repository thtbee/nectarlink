#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""Release notes for GitHub: a short summary in a paragraph, then the full
list in a section that opens on a click.

  release-notes.py commits <kind> <from> <to> [summary]
      For a nightly or a canary: the feat, fix and perf commits from <from>
      to <to>. The summary is the paragraph to show; without one, it's
      written from the commits. Prints nothing when nothing is listed and
      no summary is given.

  release-notes.py changelog <version> <CHANGELOG.md>
      For a release: that version's section. A paragraph under its heading,
      before the first "###", is the summary; without one, it's written from
      the section. Wrapped lines are joined, since GitHub shows every line
      break in release notes. A "### Downloads" part shows under the
      summary, outside the section that opens on a click.

GitHub refuses release notes over 125,000 characters, so a list that would
pass that stops at a whole item, with a line saying how many more there are
and where to read them.
"""

import re
import subprocess
import sys

# "fix(android)!: the thing" -> ("fix", "the thing").
COMMIT = re.compile(r"^(feat|fix|perf)(?:\([^)]*\))?!?:\s*(.+)$")
# A squash merge's PR number after the issue's: "thing (#781) (#795)".
TWO_REFS = re.compile(r"(\(#\d+\)) \(#\d+\)$")
# A changelog item's first, bold sentence: "- **Does this.** More..." -> "Does this".
BOLD = re.compile(r"^- \*\*(.+?)\.?\*\*")

HIGHLIGHTS = 3
# GitHub's limit is 125,000 characters; room for what GitHub or a person adds.
MAX_NOTES = 120_000


def typed_changes(subjects: list[str]) -> list[tuple[str, str]]:
    """The commits worth listing, newest first, each once, as (kind, text)."""
    seen: set[str] = set()
    out: list[tuple[str, str]] = []
    for subject in subjects:
        match = COMMIT.match(subject.strip())
        if not match:
            continue
        kind, text = match.groups()
        text = TWO_REFS.sub(r"\1", text)
        text = text[0].upper() + text[1:]
        if text in seen:
            continue
        seen.add(text)
        out.append((kind, text))
    return out


def counted(n: int, one: str, many: str) -> str:
    return f"{n} {one if n == 1 else many}"


def joined(parts: list[str]) -> str:
    """ "a", "a and b", "a, b and c"."""
    if len(parts) <= 1:
        return "".join(parts)
    return ", ".join(parts[:-1]) + " and " + parts[-1]


def commits_summary(kind: str, changes: list[tuple[str, str]]) -> str:
    """A paragraph from the commits: how many of each, then the highlights."""
    new = [t for k, t in changes if k == "feat"]
    fixed = [t for k, t in changes if k == "fix"]
    faster = [t for k, t in changes if k == "perf"]
    counts = []
    if new:
        counts.append(counted(len(new), "new feature", "new features"))
    if fixed:
        counts.append(counted(len(fixed), "fix", "fixes"))
    if faster:
        counts.append(counted(len(faster), "speed-up", "speed-ups"))
    text = f"This {kind} brings {joined(counts)}."
    if new:
        text += " New: " + "; ".join(lower_first(t) for t in new[:HIGHLIGHTS]) + "."
    shown = HIGHLIGHTS - min(len(new), HIGHLIGHTS)
    if fixed and shown > 0:
        text += " Fixed: " + "; ".join(lower_first(t) for t in fixed[:shown]) + "."
    return text


def lower_first(text: str) -> str:
    """Lowercases the first letter, unless the word is an acronym or a name (PC, USB, Windows)."""
    word = text.split(" ", 1)[0]
    if len(word) > 1 and (word[1].isupper() or word in NAMES):
        return text
    return text[0].lower() + text[1:]


NAMES = {"Android", "Windows", "Linux", "macOS", "NectarLink", "Bluetooth", "Wi-Fi", "Nectar", "Deck", "Shelf"}


def change_lines(changes: list[tuple[str, str]]) -> list[str]:
    """The full list, grouped as New, Fixed and Faster."""
    lines: list[str] = []
    for kind, title in (("feat", "New"), ("fix", "Fixed"), ("perf", "Faster")):
        items = [t for k, t in changes if k == kind]
        if items:
            if lines:
                lines.append("")
            lines.append(f"**{title}**")
            lines.append("")
            lines.extend(f"- {t}" for t in items)
    return lines


def with_details(summary: str, body: list[str], label: str, shown: list[str] = (), more: str = "") -> str:
    """The summary and `shown`, then `body` in a section that opens on a
    click, cut at a whole item to keep under MAX_NOTES; `more` is where the
    rest can be read."""

    def render(lines: list[str], extra: list[str]) -> str:
        out = [summary]
        if shown:
            out += ["", *shown]
        if lines:
            out += ["", "<details>", f"<summary>{label}</summary>", "", *lines, *extra, "", "</details>"]
        return "\n".join(out) + "\n"

    text = render(body, [])
    if len(text) <= MAX_NOTES:
        return text
    items = [i for i, line in enumerate(body) if line.startswith("- ")]
    total = len(items)
    keep = len(body)
    while items:
        keep = items.pop()
        while keep and body[keep - 1] == "" or keep and body[keep - 1].startswith("#"):
            keep -= 1
        left = total - sum(1 for line in body[:keep] if line.startswith("- "))
        where = f" in [CHANGELOG.md]({more})" if more else ""
        extra = ["", f"And {counted(left, 'more change', 'more changes')}{where}."]
        text = render(body[:keep], extra)
        if len(text) <= MAX_NOTES:
            return text
    return render([], [])


def commits_notes(kind: str, subjects: list[str], summary: str = "") -> str:
    changes = typed_changes(subjects)
    if not changes:
        return with_details(summary, [], "") if summary.strip() else ""
    summary = summary.strip() or commits_summary(kind, changes)
    label = f"Everything in this {kind} ({counted(len(changes), 'change', 'changes')})"
    return with_details(summary, change_lines(changes), label)


def unwrap(lines: list[str]) -> list[str]:
    """Joins hard-wrapped lines. Headings, tables, list items, blank lines,
    HTML tags and code blocks keep their own lines."""
    out: list[str] = []
    fence = False
    for line in lines:
        if line.startswith("```"):
            fence = not fence
            out.append(line)
            continue
        if fence:
            out.append(line)
            continue
        starts = (
            line == ""
            or line.startswith(("#", "|", "<"))
            or re.match(r"^ *([-*]|[0-9]+\.) ", line) is not None
        )
        prev = out[-1] if out else ""
        if not starts and out and prev != "" and not prev.startswith(("#", "|", "```", "<")):
            out[-1] = prev + " " + line.lstrip()
        else:
            out.append(line)
    return out


def changelog_section(version: str, changelog: str) -> list[str]:
    """The lines of `version`'s section, without its heading."""
    lines = changelog.splitlines()
    start = None
    for i, line in enumerate(lines):
        parts = line.split()
        if len(parts) >= 2 and parts[0] == "##" and parts[1] == version:
            start = i + 1
            break
    if start is None:
        return []
    end = next((i for i in range(start, len(lines)) if lines[i].startswith("## ")), len(lines))
    return lines[start:end]


def changelog_summary(version: str, body: list[str]) -> str:
    """A paragraph from the section: how many under each heading, then the
    first new items' bold sentences."""
    counts: list[tuple[str, int]] = []
    new: list[str] = []
    heading = None
    for line in body:
        if line.startswith("### "):
            heading = line[4:].strip()
            counts.append((heading, 0))
        elif line.startswith("- ") and heading is not None:
            counts[-1] = (heading, counts[-1][1] + 1)
            if heading.lower() == "new" and (m := BOLD.match(line)):
                new.append(m.group(1))
    words = {
        "new": ("new feature", "new features"),
        "changed": ("change", "changes"),
        "fixed": ("fix", "fixes"),
        "faster": ("speed-up", "speed-ups"),
    }
    parts = []
    for heading, n in counts:
        if n == 0:
            continue
        one, many = words.get(heading.lower(), (f"{heading.lower()} change", f"{heading.lower()} changes"))
        parts.append(counted(n, one, many))
    text = f"NectarLink {version} brings {joined(parts)}." if parts else f"NectarLink {version}."
    if new:
        text += " Highlights: " + "; ".join(lower_first(t) for t in new[:HIGHLIGHTS]) + "."
    return text


def changelog_notes(version: str, changelog: str) -> str:
    section = changelog_section(version, changelog)
    if not any(line.strip() for line in section):
        return ""
    first = next((i for i, line in enumerate(section) if line.startswith("### ")), len(section))
    # Paragraphs stay apart; the lines inside each are joined.
    paragraphs: list[list[str]] = [[]]
    for line in section[:first]:
        if line.strip():
            paragraphs[-1].append(line.strip())
        elif paragraphs[-1]:
            paragraphs.append([])
    lead = "\n\n".join(" ".join(p) for p in paragraphs if p)
    body = unwrap(section[first:])
    while body and body[-1] == "":
        body.pop()
    while body and body[0] == "":
        body.pop(0)
    summary = lead or changelog_summary(version, section[first:])
    shown: list[str] = []
    if body and body[0].strip().lower() == "### downloads":
        end = next((i for i in range(1, len(body)) if body[i].startswith("### ")), len(body))
        shown = body[:end]
        body = body[end:]
        while shown and shown[-1] == "":
            shown.pop()
    items = sum(1 for line in body if line.startswith("- "))
    label = f"Everything in {version} ({counted(items, 'change', 'changes')})"
    more = f"https://github.com/thtbee/nectarlink/blob/v{version}/CHANGELOG.md"
    return with_details(summary, body, label, shown, more)


def main() -> None:
    args = sys.argv[1:]
    if len(args) >= 4 and args[0] == "commits":
        kind, start, end = args[1:4]
        summary = args[4] if len(args) > 4 else ""
        log = subprocess.run(
            ["git", "log", "--format=%s", f"{start}..{end}"],
            check=True,
            capture_output=True,
            text=True,
            encoding="utf-8",
        )
        sys.stdout.write(commits_notes(kind, log.stdout.splitlines(), summary))
    elif len(args) == 3 and args[0] == "changelog":
        with open(args[2], encoding="utf-8") as f:
            sys.stdout.write(changelog_notes(args[1], f.read()))
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main()
