#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""Keeps log lines in the Rust code private by construction.

The activity log (nectarlink_core::diag) hides any field it doesn't know is
safe, and strips folders and addresses from text. Two things it can't check
are checked here:

1. A log message is fixed text. `warn!("can't open {path}")` puts a value in
   the message, where no field rule applies; values go in fields instead:
   `warn!(error = %e, "can't open the file")`.
2. A device is logged by its short ID (`peer = %id.short()`), never the
   whole one (`%peer`, `device = %d.id`).

A line that has to do otherwise says why, with `// log-ok: <reason>` on it
or the line before. Unit tests written in the file (`#[cfg(test)] mod tests {`)
aren't checked: only that module's own `{...}` is skipped, so the code after
it is, also when the module sits inside another one (a platform's `mod imp`).
A `mod tests;` declaration skips nothing.

Usage: check_log_privacy.py [root]. Exits 1 and lists what's wrong.
"""

import re
import sys
from pathlib import Path

MACRO = re.compile(r"\b(?:tracing::)?(trace|debug|info|warn|error)!\(")
# Also over several lines, with a `\` line continuation.
STRING = re.compile(r'"((?:[^"\\]|\\.)*)"', re.S)
DEVICE_FIELD = re.compile(r"\b(peer|device|from)\s*=\s*%\s*([^,]+?)\s*(?:,|$)")
# `%peer` is short for `peer = %peer`: the whole ID.
DEVICE_SHORTHAND = re.compile(r"(?<![\w.])[%?]\s*(peer|device|from)\b(?!\s*[.=(])")
VALUE_IN_TEXT = re.compile(r"(?<!\{)\{(?!\{)")
# Only a test module written inline: `mod tests;` declares one in its own file.
TESTS = re.compile(r"#\[cfg\(test\)\]\s*mod tests\s*\{")
# What can hold a brace that isn't one: a raw string (`r#"{"#`), a char
# literal (`'{'`, `'\''`) as opposed to a lifetime (`'a`).
RAW_STRING = re.compile(r'(?<![\w])[bc]?r(#*)"')
# A whole string literal, also one with a `\` line continuation.
STRING_SPAN = re.compile(r'"(?:[^"\\]|\\.)*"', re.S)
CHAR = re.compile(r"'(?:[^'\\\n]|\\(?:x[0-9a-fA-F]{2}|u\{[0-9a-fA-F][0-9a-fA-F_]*\}|.))'")
DIRS = ("core", "desktop")


def macro_bodies(source):
    """(line number, body) for each tracing macro call in `source`."""
    for m in MACRO.finditer(source):
        i, depth = m.end(), 1
        while i < len(source) and depth:
            c = source[i]
            if c == '"':
                s = STRING.match(source, i)
                i = s.end() if s else i + 1
                continue
            if c == "(":
                depth += 1
            elif c == ")":
                depth -= 1
            i += 1
        yield source.count("\n", 0, m.start()) + 1, source[m.end() : i - 1]


def top_level_strings(body):
    """(start, text) of each string literal in `body` outside any brackets,
    so `format!("{:.1}", x)` as a field's value isn't taken for the message."""
    i, depth = 0, 0
    while i < len(body):
        c = body[i]
        if c == '"':
            m = STRING.match(body, i)
            if not m:
                return
            if depth == 0:
                yield i, m.group(1)
            i = m.end()
            continue
        if c in "([{":
            depth += 1
        elif c in ")]}":
            depth -= 1
        i += 1


def message(body):
    """The message: the first top-level string that isn't a field's value."""
    for start, text in top_level_strings(body):
        before = body[:start].rstrip()
        if before.endswith("=") or before.endswith("target:"):
            continue
        return text
    return None


def skip(source, i):
    """Just past the comment, string, raw string or char literal starting at
    `i`, or None when `i` is in plain code. A literal that never closes runs to
    the end."""
    n = len(source)
    if source.startswith("//", i):
        end = source.find("\n", i)
        return n if end < 0 else end
    if source.startswith("/*", i):
        nested = 0
        while i < n:
            if source.startswith("/*", i):
                nested, i = nested + 1, i + 2
            elif source.startswith("*/", i):
                nested, i = nested - 1, i + 2
                if not nested:
                    return i
            else:
                i += 1
        return n
    raw = RAW_STRING.match(source, i)
    if raw:
        end = source.find('"' + raw.group(1), raw.end())
        return n if end < 0 else end + 1 + len(raw.group(1))
    c = source[i]
    if c == '"':
        s = STRING_SPAN.match(source, i)
        return s.end() if s else n
    if c == "'":
        ch = CHAR.match(source, i)
        return ch.end() if ch else None
    return None


def block_end(source, open_at):
    """Just past the `}` that closes the `{` at `open_at`, or None. Braces in
    strings, raw strings, char literals and comments don't count."""
    i, depth, n = open_at, 0, len(source)
    while i < n:
        past = skip(source, i)
        if past is not None:
            i = past
            continue
        c = source[i]
        if c == "{":
            depth += 1
        elif c == "}":
            depth -= 1
            if not depth:
                return i + 1
        i += 1
    return None


def without_tests(source):
    """`source` with each inline unit test module blanked out. Its line breaks
    stay, so what's reported keeps its line number; a module that never closes
    cuts the rest of the file. A header inside a string or comment isn't one."""
    kept, at, i, n = [], 0, 0, len(source)
    while i < n:
        past = skip(source, i)
        if past is not None:
            i = past
            continue
        m = TESTS.match(source, i) if source[i] == "#" else None
        if not m:
            i += 1
            continue
        kept.append(source[at:i])
        end = block_end(source, m.end() - 1)
        if end is None:
            return "".join(kept)
        kept.append("\n" * source.count("\n", i, end))
        at = i = end
    kept.append(source[at:])
    return "".join(kept)


def problems(path, source):
    lines = source.splitlines()
    for line_no, body in macro_bodies(source):
        span = "\n".join(lines[max(0, line_no - 2) : line_no + body.count("\n")])
        if "log-ok:" in span:
            continue
        text = message(body)
        if text is not None and VALUE_IN_TEXT.search(text):
            yield f"{path}:{line_no}: the log message has a value in it; put it in a field: {text!r}"
        flat = " ".join(body.split())
        for name, value in DEVICE_FIELD.findall(flat):
            if not (value.endswith(".short()") or value.startswith("diag::peer(")):
                yield f"{path}:{line_no}: log `{name}` by its short ID (`.short()`), not `{value}`"
        for name in DEVICE_SHORTHAND.findall(flat):
            yield f"{path}:{line_no}: log `{name}` by its short ID (`{name} = %{name}.short()`), not `%{name}`"


def main(argv):
    root = Path(argv[1]) if len(argv) > 1 else Path(".")
    found = []
    for top in DIRS:
        for path in sorted((root / top).rglob("*.rs")):
            if "target" in path.parts:
                continue
            source = without_tests(path.read_text(encoding="utf-8"))
            found += problems(path.relative_to(root).as_posix(), source)
    for p in found:
        print(p)
    if found:
        print(f"\n{len(found)} log line(s) could leak personal details; see .github/scripts/check_log_privacy.py")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
