#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""The Chinese What's new (docs/CHANGELOG.zh-CN.md) against CHANGELOG.md.

    python .github/scripts/whats_new_zh.py            # check
    python .github/scripts/whats_new_zh.py --update   # rewrite the list

What's new shows one line per entry: its bold lead, or its first sentence.
docs/CHANGELOG.zh-CN.md has those lines, each with its Chinese under it:

    - Hide the tray icon
      隐藏托盘图标

The apps look a line up by its English (whats_new.rs), so one that's new,
changed or has no Chinese yet shows in English. The check warns about those of
the newest version, and about Chinese whose English is gone, and never fails
for them: a changelog entry doesn't wait for its translation. It fails only on
Chinese that would show wrong, since the lines are plain text.

--update lists every line of the newest version in the changelog's order,
keeps all the Chinese there is, and puts Chinese whose English is gone under
"Unused", to move to the line that replaced it or delete.
"""

import argparse
import os
import re
import sys
import unicodedata
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
ENGLISH = "CHANGELOG.md"
CHINESE = "docs/CHANGELOG.zh-CN.md"
UNUSED = "Unused"
# Two lines of the PC's panel, in half-width characters.
MAX_WIDTH = 96

INTRO = """\
# 更新内容（简体中文）

The lines of What's new in Simplified Chinese. Write the Chinese under its
English line, indented by two spaces, as plain text on one line: no `**`,
backticks or links, no full stop, and at most 48 characters. Leave the English
line as it is; the apps find the Chinese by it. A line without Chinese shows
in English. Names of features and settings are the ones the app shows in
Chinese ([docs/translating.md](translating.md)). The whole entry behind a
line is in [CHANGELOG.md](../CHANGELOG.md).

`python .github/scripts/whats_new_zh.py --update` adds the lines that are
missing.
"""


def link_at(text):
    """`[label](url)` at the start of `text`: the label and its length."""
    close = text.find("](")
    if close < 0:
        return None
    label = text[1:close]
    end = text.find(")", close + 2)
    if "[" in label or end < 0 or re.search(r"\s", text[close + 2 : end]):
        return None
    return label, end + 1


def plain(text):
    """whats_new.rs's `plain`: the text without `**`, backticks and link targets."""
    out = []
    while (start := text.find("[")) >= 0:
        out.append(text[:start])
        link = link_at(text[start:])
        out.append(link[0] if link else "[")
        text = text[start + (link[1] if link else 1) :]
    return "".join([*out, text]).replace("**", "").replace("`", "")


def drop_references(text):
    """whats_new.rs's `drop_references`: the text without "(#123)" and "(@name)"."""
    out = ""
    while (start := text.find("(")) >= 0 and (close := text.find(")", start)) >= 0:
        out += text[:start]
        inner = text[start + 1 : close]
        if "#" in inner or "@" in inner:
            out = out.rstrip(" ")
        else:
            out += text[start : close + 1]
        text = text[close + 1 :]
    return out + text


def sentence(entry):
    """whats_new.rs's `sentence`: the line What's new shows for an entry."""
    title, rest = "", entry
    if entry.startswith("**") and (end := entry.find("**", 2)) >= 0:
        title = plain(entry[2:end].strip().rstrip(",:").rstrip())
        rest = entry[end + 2 :]
    if not title:
        title = plain(rest.strip()).split(" Thanks to ", 1)[0].split(". ", 1)[0]
        title = drop_references(title)
    return title.strip().rstrip(".").rstrip()


def changelog(text):
    """Each version's sections and their lines: [(version, [(title, [line])])]."""
    versions, item, skipped = [], None, False

    def finish():
        nonlocal item
        if item is not None and versions and versions[-1][1]:
            line, lines = sentence(" ".join(item)), versions[-1][1][-1][1]
            if line and line not in lines:
                lines.append(line)
        item = None

    for line in text.splitlines():
        if line.startswith("## "):
            finish()
            versions.append((line[3:].strip().rsplit(" (", 1)[0].strip(), []))
            skipped = False
        elif line.startswith("### "):
            finish()
            skipped = line[4:].strip() in ("Downloads", "Thanks")
            if not skipped and versions:
                versions[-1][1].append((line[4:].strip(), []))
        elif skipped:
            continue
        elif line.startswith("- "):
            finish()
            item = [line[2:].strip()]
        elif item is not None and line.startswith("  ") and line.strip():
            item.append(line.strip())
        elif not line.strip():
            finish()
    finish()
    return versions


def problem(chinese):
    """Why a Chinese line would show wrong, or None."""
    if re.search(r"\*|`|\]\(|[<>\[\]]|://", chinese):
        return "has markup or a link: What's new shows plain text"
    if not re.search(r"[\u4e00-\u9fff]", chinese):
        return "has no Chinese in it"
    width = sum(2 if unicodedata.east_asian_width(c) in "WF" else 1 for c in chinese)
    if width > MAX_WIDTH:
        return f"is too long: {width} wide, and {MAX_WIDTH} fit (a Chinese character is 2)"
    return None


def translations(text):
    """The file's versions, its Chinese by English line, and what's wrong in it."""
    versions, texts, errors = [], {}, []
    english = None
    for number, line in enumerate(text.splitlines(), 1):
        before, english = english, None
        if line.startswith("## "):
            versions.append(line[3:].strip())
        elif not versions or not line.strip() or line.startswith("### "):
            continue
        elif line.startswith("- "):
            english = line[2:].strip()
        elif line.startswith("  ") and before:
            chinese = line.strip()
            if why := problem(chinese):
                errors.append((number, f"The Chinese {why}"))
            if texts.setdefault(before, chinese) != chinese:
                errors.append((number, f'"{before}" has two different Chinese texts'))
        else:
            errors.append((number, 'Not "- English" or its Chinese on one line, indented by two spaces'))
    return versions, texts, errors


def compare(english, chinese):
    """(lines of the newest version without Chinese, Chinese whose English is gone, errors)."""
    versions = changelog(english)
    _, texts, errors = translations(chinese)
    newest = [line for _, lines in versions[0][1] for line in lines] if versions else []
    known = {line for _, sections in versions for _, lines in sections for line in lines}
    missing = [line for line in dict.fromkeys(newest) if line not in texts]
    return missing, [line for line in texts if line not in known], errors


def updated(english, chinese):
    """docs/CHANGELOG.zh-CN.md with every line of the newest version, and all the Chinese it had."""
    versions = changelog(english)
    _, texts, _ = translations(chinese)
    out, placed = [INTRO], set()

    def add(line):
        placed.add(line)
        out.append(f"- {line}\n" + (f"  {texts[line]}\n" if line in texts else ""))

    for index, (version, sections) in enumerate(versions):
        # Of an older version, only what has its Chinese.
        listed = [
            (title, [x for x in lines if x not in placed and (index == 0 or x in texts)])
            for title, lines in sections
        ]
        if any(lines for _, lines in listed):
            out.append(f"\n## {version}\n")
        for title, lines in listed:
            if lines:
                out.append(f"\n### {title}\n\n")
                for line in lines:
                    add(line)
    unused = [line for line in texts if line not in placed]
    if unused:
        out.append(f"\n## {UNUSED}\n\n")
        for line in unused:
            add(line)
    return "".join(out)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--update", action="store_true", help="list the newest version's lines, keeping the Chinese")
    args = parser.parse_args()
    for stream in (sys.stdout, sys.stderr):
        stream.reconfigure(encoding="utf-8")
    path = ROOT / CHINESE
    english = (ROOT / ENGLISH).read_text(encoding="utf-8")
    chinese = path.read_text(encoding="utf-8")
    missing, unused, errors = compare(english, chinese)
    on_github = os.environ.get("GITHUB_ACTIONS") == "true"
    for number, why in errors:
        print(f"::error file={CHINESE},line={number}::{why}" if on_github else f"{CHINESE}:{number}: {why}")
    if errors:
        # Rewriting it now could lose what can't be read.
        return 1
    if args.update:
        path.write_text(updated(english, chinese), encoding="utf-8", newline="\n")
    for lines, what in ((missing, "without Chinese, shown in English"), (unused, "whose English is gone")):
        if lines:
            print(f"{'::warning file=' + CHINESE + '::' if on_github else ''}{len(lines)} line(s) {what}")
            for line in lines:
                print(f"  - {line}")
    if not missing and not unused:
        print("Every line of the newest version has its Chinese.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
