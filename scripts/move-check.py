# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""Proves a commit (or a range) only moves code.

    python scripts/move-check.py [REV] [--allow-qstranslate CONTEXT]...
    python scripts/move-check.py --self-test

REV is a commit (checked against its first parent; the default is HEAD) or a
range: `A..B` compares A with B, `A...B` compares B with where it left A. A
range is checked as one change, as it would be squashed.

Every line the change adds must be a line it removes somewhere else, and every
line it removes must come back somewhere else. Removed and added lines are
paired up one to one, across all files. A pair matches when the two lines are:

  1. identical; or, in Rust, QML, Kotlin and C++ files only,
  2. identical apart from their leading spaces and tabs (a moved block
     reindented; spaces inside or at the end of a line still count);
  3. identical apart from that and a visibility modifier at the start of the
     line: Rust `pub`, `pub(crate)`, `pub(super)`, `pub(self)`, `pub(in path)`;
     Kotlin `public`, `internal`, `private`, `protected` (after any
     annotations on the same line); C++ `static` on a line with no indent;
  4. with `--allow-qstranslate Context`, a QML line that differs only in
     `qsTranslate("Context", ` where the removed line has `qsTr(`.

These lines need no partner, added or removed (the structure a move needs):

  - blank lines, and an SPDX license line or the app-store permission's in a
    file's first five lines;
  - Rust: `use` statements (also over several lines) and `mod name;` lines,
    with or without visibility; `mod name {` and inherent `impl Type {`
    headers, with their closing `}` when that changes too;
  - `desktop/app/build.rs`: the lines of its QML file lists;
  - QML: `import` lines, `pragma Singleton`, and a line that places a
    component this change adds (`Name {}`, or `Name {` with its closing `}`);
  - Kotlin: `import` and `package` lines;
  - C++: `#include`, `#pragma once`, and `namespace name {` with its
    closing `}`.

Anything else is printed and the exit code is 1. Exit code 2 means it
couldn't read the change.

What it can't see: moving a line inside a file counts as a move, so it proves
no line changed, not that lines kept their order; and a reindented line inside
a multi-line string literal changes the string. Read the diff of a move for
those. Binary files pass only when the same file is deleted elsewhere.
"""

import argparse
import os
import re
import subprocess
import sys
import tempfile
from collections import defaultdict
from dataclasses import dataclass, field

EMPTY_TREE = "4b825dc642cb6eb9a060e54bf8d69288fbee4904"
ZERO_SHA = re.compile(r"^0+$")

LANGUAGES = {
    ".rs": "rust",
    ".qml": "qml",
    ".kt": "kotlin",
    ".kts": "kotlin",
    ".cpp": "cpp",
    ".cc": "cpp",
    ".cxx": "cpp",
    ".h": "cpp",
    ".hh": "cpp",
    ".hpp": "cpp",
    ".mm": "cpp",
}

RUST_VIS = r"pub(?:\s*\((?:crate|super|self|in\s+[\w:]+)\))?\s+"
RUST_USE = re.compile(rf"^(?:{RUST_VIS})?use\s")
RUST_USE_STATEMENT = re.compile(rf"^(?:{RUST_VIS})?use\s+[\w:{{}}*,\s]+;$")
RUST_MOD = re.compile(rf"^(?:{RUST_VIS})?mod\s+\w+\s*;$")
RUST_MOD_OPEN = re.compile(rf"^(?:{RUST_VIS})?mod\s+\w+\s*\{{$")
RUST_IMPL_OPEN = re.compile(r"^(?:unsafe\s+)?impl(?:<[^{};]*>)?\s+[\w:<>, ']+(?:\s+where\s+[^{};]+)?\s*\{$")
RUST_VIS_PREFIX = re.compile(rf"^{RUST_VIS}")
KOTLIN_IMPORT = re.compile(r"^import\s+[\w.`]+(?:\.\*)?(?:\s+as\s+\w+)?$")
KOTLIN_PACKAGE = re.compile(r"^package\s+[\w.`]+$")
KOTLIN_VIS_PREFIX = re.compile(r"^((?:@[\w.]+(?:\([^()]*\))?\s+)*)(?:public|internal|private|protected)\s+")
QML_IMPORT = re.compile(r'^import\s+(?:"[^"]*"|[\w.]+)(?:\s+\d+(?:\.\d+)?)?(?:\s+as\s+\w+)?$')
QML_PRAGMA = re.compile(r"^pragma\s+Singleton$")
QML_PLACE_ONE_LINE = re.compile(r"^(\w+)\s*\{\s*\}$")
QML_PLACE_OPEN = re.compile(r"^(\w+)\s*\{$")
CPP_INCLUDE = re.compile(r'^#\s*include\s*(?:<[^>]+>|"[^"]+")$')
CPP_PRAGMA_ONCE = re.compile(r"^#\s*pragma\s+once$")
CPP_NAMESPACE_OPEN = re.compile(r"^namespace(?:\s+[\w:]+)?\s*\{$")
CPP_STATIC_PREFIX = re.compile(r"^static\s+")
CLOSER = re.compile(r"^\}$")
CPP_CLOSER = re.compile(r"^\}\s*(?://.*)?$")
SPDX = re.compile(
    r"^(?://|#|/\*|<!--|--)\s*(?:SPDX-License-Identifier:\s*\S+"
    r"|Additional permission: LICENSES/APP-STORE-EXCEPTION\.md)(?:\s*(?:\*/|-->))?$"
)
BUILD_RS_QML_START = re.compile(r"^const QML\w*: &\[&str\]\s*=")
BUILD_RS_QML_LINE = re.compile(r'^(?:const QML\w*: &\[&str\]\s*=\s*)?(?:&\[)?\s*(?:"qml/[^"]+\.qml"\s*,?\s*)*(?:\]\s*;)?$')


class GitError(Exception):
    pass


def git(cwd, *args, env=None):
    result = subprocess.run(["git", *args], cwd=cwd, capture_output=True, env=env)
    if result.returncode != 0:
        raise GitError(f"git {' '.join(args)}: {result.stderr.decode('utf-8', 'replace').strip()}")
    return result.stdout


def text(data):
    return data.decode("utf-8", "surrogateescape")


def language(path):
    return LANGUAGES.get(os.path.splitext(path)[1].lower(), "other")


def indent(line):
    return len(line) - len(line.lstrip(" \t"))


@dataclass
class Line:
    side: str  # "+" added, "-" removed
    path: str
    number: int
    text: str
    lang: str
    allowed: str = ""  # why it needs no partner
    tier: str = ""  # how it was paired


@dataclass
class Result:
    base: str
    head: str
    added: list = field(default_factory=list)
    removed: list = field(default_factory=list)
    other: list = field(default_factory=list)  # changes that aren't lines

    @property
    def unmatched(self):
        return [line for line in self.added + self.removed if not line.allowed and not line.tier]

    @property
    def ok(self):
        return not self.unmatched and not self.other


def resolve(cwd, rev):
    """The two tree-ish revisions a REV argument compares."""
    if "..." in rev:
        left, right = rev.split("...", 1)
        right = right or "HEAD"
        base = text(git(cwd, "merge-base", left or "HEAD", right)).strip()
        return base, right
    if ".." in rev:
        left, right = rev.split("..", 1)
        return left or "HEAD", right or "HEAD"
    parents = text(git(cwd, "rev-list", "--parents", "-n", "1", rev)).split()
    return (parents[1] if len(parents) > 1 else EMPTY_TREE), rev


def unquote(path):
    """A path as git prints it in a patch header, without quotes or escapes."""
    if not path.startswith('"'):
        return path
    raw = path[1:-1].encode("utf-8", "surrogateescape").decode("unicode_escape")
    return raw.encode("latin-1").decode("utf-8", "surrogateescape")


def changed_files(cwd, base, head):
    """Per path: old and new blob ids (None when absent), modes, whether binary."""
    files = {}
    raw = text(git(cwd, "diff", "--raw", "-z", "--no-renames", "--no-abbrev", base, head, "--")).split("\0")
    i = 0
    while i + 1 < len(raw) and raw[i]:
        meta, path = raw[i], raw[i + 1]
        old_mode, new_mode, old_sha, new_sha, status = meta.lstrip(":").split()
        files[path] = {
            "old": None if ZERO_SHA.match(old_sha) else old_sha,
            "new": None if ZERO_SHA.match(new_sha) else new_sha,
            "old_mode": old_mode,
            "new_mode": new_mode,
            "status": status,
            "binary": False,
        }
        i += 2
    numstat = text(git(cwd, "diff", "--numstat", "-z", "--no-renames", base, head, "--")).split("\0")
    for record in numstat:
        parts = record.split("\t", 2)
        if len(parts) == 3 and parts[0] == "-" and parts[1] == "-" and parts[2] in files:
            files[parts[2]]["binary"] = True
    return files


def patch_lines(cwd, base, head):
    """The removed and added lines of the change, with their line numbers."""
    out = text(
        git(
            cwd,
            "-c",
            "core.quotepath=off",
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--no-renames",
            "-U0",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            base,
            head,
            "--",
        )
    )
    removed, added = [], []
    old_path = new_path = None
    old_no = new_no = 0
    in_hunk = False
    for raw in out.split("\n"):
        if raw.startswith("diff --git "):
            in_hunk = False
            old_path = new_path = None
        elif not in_hunk and raw.startswith("--- "):
            name = unquote(raw[4:].rstrip("\t"))
            old_path = None if name == "/dev/null" else name[2:]
        elif not in_hunk and raw.startswith("+++ "):
            name = unquote(raw[4:].rstrip("\t"))
            new_path = None if name == "/dev/null" else name[2:]
        elif raw.startswith("@@ "):
            match = re.match(r"^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@", raw)
            old_no, new_no = int(match.group(1)), int(match.group(2))
            in_hunk = True
        elif in_hunk and raw.startswith("-"):
            removed.append((old_path, old_no, raw[1:].rstrip("\r")))
            old_no += 1
        elif in_hunk and raw.startswith("+"):
            added.append((new_path, new_no, raw[1:].rstrip("\r")))
            new_no += 1
    return removed, added


def blob_lines(cwd, sha):
    if sha is None:
        return []
    return [line.rstrip("\r") for line in text(git(cwd, "cat-file", "blob", sha)).split("\n")]


def braces(line):
    """`{` minus `}` in a C++ line, outside literals and comments."""
    line = re.sub(r'"(?:\\.|[^"\\])*"' + r"|'(?:\\.|[^'\\])*'", "", line)
    line = re.sub(r"/\*.*?\*/", "", line).split("//", 1)[0]
    return line.count("{") - line.count("}")


def closer_of(lines, start, closer, lang):
    """The line number (1-based) that closes the block opened at `start`.

    Rust and QML are formatted, so it's the next line at the header's indent.
    C++ doesn't indent namespace bodies, so there braces are counted.
    """
    if lang == "cpp":
        depth = 0
        for number in range(start, len(lines) + 1):
            depth += braces(lines[number - 1])
            if depth <= 0:
                return number if number > start and closer.match(lines[number - 1].strip()) else None
        return None
    depth = indent(lines[start - 1])
    for number in range(start + 1, len(lines) + 1):
        line = lines[number - 1]
        if not line.strip():
            continue
        if indent(line) < depth:
            return None
        if indent(line) == depth:
            return number if closer.match(line.strip()) else None
    return None


def structure(path, lines, changed, new_components):
    """Which of the `changed` line numbers are structural, and why."""
    lang = language(path)
    allowed = {}
    for number in changed:
        line = lines[number - 1] if number <= len(lines) else ""
        stripped = line.strip()
        if not stripped:
            allowed[number] = "blank line"
        elif number <= 5 and SPDX.match(stripped):
            allowed[number] = "license header"

    def block(number, opener_kind, closer):
        # The header's own closing brace when the change shows it; otherwise,
        # since a diff may line up braces either way, a changed closing brace
        # at the header's indent in the same file (the nearest one).
        allowed[number] = opener_kind
        end = closer_of(lines, number, closer, lang)
        if end is None or end not in changed or end in allowed:
            depth = indent(lines[number - 1])
            spare = [
                n
                for n in changed
                if n not in allowed
                and n <= len(lines)
                and indent(lines[n - 1]) == depth
                and closer.match(lines[n - 1].strip())
            ]
            end = min(spare, key=lambda n: (n < number, abs(n - number)), default=None)
        if end is not None:
            allowed[end] = opener_kind + " (closing brace)"

    if lang == "rust":
        number = 1
        while number <= len(lines):
            stripped = lines[number - 1].strip()
            if RUST_USE.match(stripped):
                end = number
                while end < len(lines) and ";" not in lines[end - 1]:
                    end += 1
                statement = " ".join(lines[n - 1].strip() for n in range(number, end + 1))
                if RUST_USE_STATEMENT.match(statement):
                    for n in range(number, end + 1):
                        if n in changed:
                            allowed[n] = "use"
                    number = end + 1
                    continue
            if number in changed:
                if RUST_MOD.match(stripped):
                    allowed[number] = "mod"
                elif RUST_MOD_OPEN.match(stripped):
                    block(number, "mod block", CLOSER)
                elif RUST_IMPL_OPEN.match(stripped) and not re.search(r"\bfor\b", stripped):
                    block(number, "impl block", CLOSER)
            number += 1
        if path == "desktop/app/build.rs":
            number = 1
            while number <= len(lines):
                if BUILD_RS_QML_START.match(lines[number - 1].strip()):
                    end = number
                    while end < len(lines) and "];" not in lines[end - 1]:
                        end += 1
                    for n in range(number, end + 1):
                        if n in changed and BUILD_RS_QML_LINE.match(lines[n - 1].strip()):
                            allowed[n] = "build.rs QML list"
                    number = end
                number += 1
    elif lang == "qml":
        for number in sorted(changed):
            stripped = lines[number - 1].strip()
            if QML_IMPORT.match(stripped):
                allowed[number] = "import"
            elif QML_PRAGMA.match(stripped):
                allowed[number] = "pragma Singleton"
            else:
                one = QML_PLACE_ONE_LINE.match(stripped)
                opened = QML_PLACE_OPEN.match(stripped)
                if one and one.group(1) in new_components:
                    allowed[number] = "places a new component"
                elif opened and opened.group(1) in new_components:
                    block(number, "places a new component", CLOSER)
    elif lang == "kotlin":
        for number in changed:
            stripped = lines[number - 1].strip()
            if KOTLIN_IMPORT.match(stripped):
                allowed[number] = "import"
            elif KOTLIN_PACKAGE.match(stripped):
                allowed[number] = "package"
    elif lang == "cpp":
        for number in sorted(changed):
            stripped = lines[number - 1].strip()
            if CPP_INCLUDE.match(stripped):
                allowed[number] = "#include"
            elif CPP_PRAGMA_ONCE.match(stripped):
                allowed[number] = "#pragma once"
            elif CPP_NAMESPACE_OPEN.match(stripped):
                block(number, "namespace", CPP_CLOSER)
    return {n: why for n, why in allowed.items() if n in changed}


def keys(line, contexts):
    """The keys a line pairs on, one per tier (None where a tier doesn't apply)."""
    lang = line.lang
    if lang == "other":
        return [("exact", (os.path.splitext(line.path)[1].lower(), line.text))]
    body = line.text.lstrip(" \t")
    tiers = [("exact", (lang, line.text)), ("reindented", (lang, body))]
    if lang == "rust":
        tiers.append(("visibility", (lang, RUST_VIS_PREFIX.sub("", body))))
    elif lang == "kotlin":
        tiers.append(("visibility", (lang, KOTLIN_VIS_PREFIX.sub(r"\1", body))))
    elif lang == "cpp":
        tiers.append(("visibility", (lang, CPP_STATIC_PREFIX.sub("", body) if indent(line.text) == 0 else body)))
    elif lang == "qml" and contexts and line.side == "+":
        rewritten = body
        for context in contexts:
            rewritten = rewritten.replace(f'qsTranslate("{context}", ', "qsTr(")
        if rewritten != body:
            tiers.append(("qsTranslate", (lang, rewritten)))
    elif lang == "qml" and contexts:
        tiers.append(("qsTranslate", (lang, body)))
    return tiers


TIERS = ["exact", "reindented", "visibility", "qsTranslate"]


def pair(removed, added, contexts):
    pools = {tier: defaultdict(list) for tier in TIERS}
    for line in removed:
        if line.allowed:
            continue
        for tier, key in keys(line, contexts):
            pools[tier][key].append(line)
    for tier in TIERS:
        for line in added:
            if line.allowed or line.tier:
                continue
            key = dict(keys(line, contexts)).get(tier)
            if key is None:
                continue
            candidates = pools[tier].get(key)
            while candidates:
                partner = candidates.pop()
                if not partner.tier:
                    partner.tier = line.tier = tier
                    break


def check(cwd, base, head, contexts=()):
    files = changed_files(cwd, base, head)
    result = Result(base, head)
    removed_blobs = defaultdict(int)
    for info in files.values():
        if info["status"] == "D":
            removed_blobs[info["old"]] += 1
    for path, info in sorted(files.items()):
        if info["status"] == "M" and info["old_mode"] != info["new_mode"]:
            result.other.append(f"{path}: mode {info['old_mode']} -> {info['new_mode']}")
        if info["binary"]:
            if info["status"] == "A" and removed_blobs[info["new"]] > 0:
                removed_blobs[info["new"]] -= 1
            elif info["status"] != "D":
                result.other.append(f"{path}: binary file changed")
    for path, info in files.items():
        if info["binary"] and info["status"] == "D" and removed_blobs[info["old"]] > 0:
            # Deleted and not added back anywhere.
            result.other.append(f"{path}: binary file deleted")
            removed_blobs[info["old"]] -= 1

    removed_raw, added_raw = patch_lines(cwd, base, head)
    new_components = {
        os.path.splitext(os.path.basename(path))[0]
        for path, info in files.items()
        if info["status"] == "A" and path.endswith(".qml")
    }
    by_path = defaultdict(lambda: ([], []))
    for path, number, line in removed_raw:
        by_path[path][0].append(Line("-", path, number, line, language(path)))
    for path, number, line in added_raw:
        by_path[path][1].append(Line("+", path, number, line, language(path)))
    for path, (removed, added) in sorted(by_path.items()):
        info = files.get(path, {})
        for lines, sha in ((removed, info.get("old")), (added, info.get("new"))):
            if not lines:
                continue
            image = blob_lines(cwd, sha)
            allowed = structure(path, image, {line.number for line in lines}, new_components)
            for line in lines:
                line.allowed = allowed.get(line.number, "")
        result.removed.extend(removed)
        result.added.extend(added)
    pair(result.removed, result.added, contexts)
    return result


def report(result, out=sys.stdout):
    counts = defaultdict(int)
    for line in result.added:
        if line.tier:
            counts[line.tier] += 1
    allowed = defaultdict(int)
    for line in result.added + result.removed:
        if line.allowed:
            allowed[f"{line.side} {line.allowed}"] += 1
    moved = sum(counts.values())
    detail = ", ".join(f"{counts[t]} {t}" for t in TIERS if counts[t])
    print(f"move-check {result.base}..{result.head}: {moved} lines moved ({detail or 'none'})", file=out)
    if allowed:
        print("  structural lines: " + ", ".join(f"{n} {k}" for k, n in sorted(allowed.items())), file=out)
    unmatched = result.unmatched
    added = [line for line in unmatched if line.side == "+"]
    removed = [line for line in unmatched if line.side == "-"]
    if added:
        print("Added lines that aren't removed anywhere:", file=out)
        for line in added:
            print(f"  + {line.path}:{line.number}: {line.text}", file=out)
    if removed:
        print("Removed lines that aren't added anywhere:", file=out)
        for line in removed:
            print(f"  - {line.path}:{line.number}: {line.text}", file=out)
    for item in result.other:
        print(f"  ! {item}", file=out)
    if result.ok:
        print("OK: a pure move.", file=out)
    else:
        print(f"FAIL: {len(unmatched) + len(result.other)} change(s) aren't part of a pure move.", file=out)


# ---- Self-test ----

BASE_FILES = {
    "src/lib.rs": """\
// SPDX-License-Identifier: MPL-2.0
//! The library.

use std::collections::HashMap;

pub struct Node {
    peers: HashMap<String, u32>,
}

impl Node {
    pub fn new() -> Self {
        Self { peers: HashMap::new() }
    }

    fn count(&self) -> usize {
        self.peers.len()
    }

    fn bump(&mut self, name: &str) -> u32 {
        let next = self.peers.get(name).copied().unwrap_or(0) + 1;
        self.peers.insert(name.to_owned(), next);
        next
    }
}

mod helpers {
    pub fn double(x: u32) -> u32 {
        x * 2
    }
}
""",
    "desktop/app/build.rs": """\
// SPDX-License-Identifier: GPL-3.0-or-later
const QML: &[&str] = &[
    "qml/Settings.qml",
];

fn main() {
    println!("{}", QML.len());
}
""",
    "desktop/app/qml/Settings.qml": """\
// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick

Item {
    Column {
        id: column
        Text { text: qsTr("Sound") }
        Rectangle {
            width: 10
            Text { text: qsTr("Volume") }
        }
    }
}
""",
    "android/Home.kt": """\
// SPDX-License-Identifier: GPL-3.0-or-later
package app.home

import androidx.compose.runtime.Composable

@Composable
fun Home() {
    Card()
}

@Composable
private fun Card() {
    Text("hi")
}
""",
    "cpp/a.cpp": """\
// SPDX-License-Identifier: GPL-3.0-or-later
#include "a.h"

static int twice(int x) {
    return x * 2;
}
""",
}


def good_move(qml_line='            Text { text: qsTranslate("SettingsPage", "Volume") }'):
    """BASE_FILES after a pure move (the QML line is the one test cases vary)."""
    return {
        "src/lib.rs": """\
// SPDX-License-Identifier: MPL-2.0
//! The library.

use std::{
    collections::HashMap,
    fmt,
};

mod bump;
mod helpers;

pub struct Node {
    peers: HashMap<String, u32>,
}

impl Node {
    pub fn new() -> Self {
        Self { peers: HashMap::new() }
    }

    fn count(&self) -> usize {
        self.peers.len()
    }
}
""",
        "src/bump.rs": """\
// SPDX-License-Identifier: MPL-2.0
use crate::Node;

impl Node {
    pub(crate) fn bump(&mut self, name: &str) -> u32 {
        let next = self.peers.get(name).copied().unwrap_or(0) + 1;
        self.peers.insert(name.to_owned(), next);
        next
    }
}
""",
        "src/helpers.rs": """\
// SPDX-License-Identifier: MPL-2.0
pub fn double(x: u32) -> u32 {
    x * 2
}
""",
        "desktop/app/build.rs": """\
// SPDX-License-Identifier: GPL-3.0-or-later
const QML: &[&str] = &[
    "qml/Settings.qml",
    "qml/components/SettingsSound.qml",
];

fn main() {
    println!("{}", QML.len());
}
""",
        "desktop/app/qml/Settings.qml": """\
// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import "components"

Item {
    Column {
        id: column
        Text { text: qsTr("Sound") }
        SettingsSound {}
    }
}
""",
        "desktop/app/qml/components/SettingsSound.qml": f"""\
// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick

        Rectangle {{
            width: 10
{qml_line}
        }}
""",
        "android/Home.kt": """\
// SPDX-License-Identifier: GPL-3.0-or-later
package app.home

import androidx.compose.runtime.Composable

@Composable
fun Home() {
    Card()
}
""",
        "android/Card.kt": """\
// SPDX-License-Identifier: GPL-3.0-or-later
package app.home

import androidx.compose.runtime.Composable
import androidx.compose.material3.Text

@Composable
internal fun Card() {
    Text("hi")
}
""",
        "cpp/a.cpp": """\
// SPDX-License-Identifier: GPL-3.0-or-later
#include "a.h"
""",
        "cpp/b.cpp": """\
// SPDX-License-Identifier: GPL-3.0-or-later
#include "b.h"

namespace {
int twice(int x) {
    return x * 2;
}
}  // namespace
""",
    }


def edited(files, path, old, new):
    files = dict(files)
    assert old in files[path], (path, old)
    files[path] = files[path].replace(old, new, 1)
    return files


def self_test():
    env = dict(os.environ, GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull)
    for name in ("GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"):
        env.pop(name, None)
    failures = []
    with tempfile.TemporaryDirectory() as repo:

        def tree(files):
            for path in list(git(repo, "ls-files", "-z", env=env).decode().split("\0")):
                if path:
                    os.remove(os.path.join(repo, path))
            for path, content in files.items():
                full = os.path.join(repo, path)
                os.makedirs(os.path.dirname(full), exist_ok=True)
                with open(full, "w", encoding="utf-8", newline="\n") as f:
                    f.write(content)
            git(repo, "add", "-A", ".", env=env)
            return text(git(repo, "write-tree", env=env)).strip()

        git(repo, "init", "-q", env=env)
        git(repo, "config", "core.autocrlf", "false", env=env)
        base = tree(BASE_FILES)
        good = good_move()
        cases = [
            # (name, files, contexts, expected flagged lines as (side, path, text))
            ("a pure move", good, ["SettingsPage"], []),
            (
                "a pure move, qsTranslate not allowed",
                good,
                [],
                [
                    ("+", "desktop/app/qml/components/SettingsSound.qml", 'qsTranslate("SettingsPage", "Volume")'),
                    ("-", "desktop/app/qml/Settings.qml", 'qsTr("Volume")'),
                ],
            ),
            (
                "a pure move, another context",
                good,
                ["MainWindow"],
                [
                    ("+", "desktop/app/qml/components/SettingsSound.qml", 'qsTranslate("SettingsPage", "Volume")'),
                    ("-", "desktop/app/qml/Settings.qml", 'qsTr("Volume")'),
                ],
            ),
            (
                "a qsTranslate rewrite that also edits the text",
                good_move('            Text { text: qsTranslate("SettingsPage", "Loudness") }'),
                ["SettingsPage"],
                [
                    ("+", "desktop/app/qml/components/SettingsSound.qml", '"Loudness"'),
                    ("-", "desktop/app/qml/Settings.qml", 'qsTr("Volume")'),
                ],
            ),
            (
                "an edit hidden inside a move",
                edited(good, "src/bump.rs", "unwrap_or(0) + 1", "unwrap_or(0) + 2"),
                ["SettingsPage"],
                [("+", "src/bump.rs", "unwrap_or(0) + 2"), ("-", "src/lib.rs", "unwrap_or(0) + 1")],
            ),
            (
                "a line dropped from a move",
                edited(good, "src/bump.rs", "        self.peers.insert(name.to_owned(), next);\n", ""),
                ["SettingsPage"],
                [("-", "src/lib.rs", "self.peers.insert")],
            ),
            (
                "spacing changed inside a moved line",
                edited(good, "src/helpers.rs", "x * 2", "x *  2"),
                ["SettingsPage"],
                [("+", "src/helpers.rs", "x *  2"), ("-", "src/lib.rs", "x * 2")],
            ),
            (
                "code on a use line",
                edited(good, "src/bump.rs", "use crate::Node;", "use crate::Node; fn evil() {}"),
                ["SettingsPage"],
                [("+", "src/bump.rs", "fn evil()")],
            ),
            (
                "a new call added beside a move",
                edited(good, "android/Home.kt", "    Card()\n", "    Card()\n    Card()\n"),
                ["SettingsPage"],
                [("+", "android/Home.kt", "Card()")],
            ),
            (
                "a moved line that changed visibility and name",
                edited(good, "android/Card.kt", "internal fun Card()", "internal fun Card2()"),
                ["SettingsPage"],
                [("+", "android/Card.kt", "fun Card2()"), ("-", "android/Home.kt", "private fun Card()")],
            ),
        ]
        for name, files, contexts, expected in cases:
            result = check(repo, base, tree(files), contexts)
            flagged = [(line.side, line.path, line.text) for line in result.unmatched]
            problems = []
            for side, path, snippet in expected:
                if not any(s == side and p == path and snippet in t for s, p, t in flagged):
                    problems.append(f"expected {side} {path}: ...{snippet}... to be flagged")
            if len(flagged) != len(expected):
                problems.append(f"flagged {len(flagged)} line(s), expected {len(expected)}")
            if result.other:
                problems.append(f"unexpected: {result.other}")
            if problems:
                failures.append((name, problems, result))
            print(f"{'ok  ' if not problems else 'FAIL'} {name}")
    for name, problems, result in failures:
        print(f"\n{name}:")
        for problem in problems:
            print(f"  {problem}")
        report(result)
    return 1 if failures else 0


def main(argv=None):
    parser = argparse.ArgumentParser(
        description="Proves a commit or range only moves code (see the top of this file for the rules)."
    )
    parser.add_argument("rev", nargs="?", default="HEAD", help="a commit, A..B or A...B (default: HEAD)")
    parser.add_argument(
        "--allow-qstranslate",
        metavar="CONTEXT",
        action="append",
        default=[],
        help='allow qsTr( -> qsTranslate("CONTEXT", on moved QML lines (repeatable)',
    )
    parser.add_argument("--self-test", action="store_true", help="check this script against its fixtures")
    args = parser.parse_args(argv)
    if args.self_test:
        return self_test()
    cwd = os.getcwd()
    try:
        base, head = resolve(cwd, args.rev)
        result = check(cwd, base, head, args.allow_qstranslate)
    except GitError as e:
        print(f"move-check: {e}", file=sys.stderr)
        return 2
    report(result)
    return 0 if result.ok else 1


if __name__ == "__main__":
    sys.exit(main())
