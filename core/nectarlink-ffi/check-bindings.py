# SPDX-License-Identifier: MPL-2.0
"""Checks that the Kotlin bindings UniFFI generates for nectarlink-ffi are the
ones recorded in kotlin-bindings.sha256, so the Android app's view of the core
changes only when someone means it to.

    python core/nectarlink-ffi/check-bindings.py            # check
    python core/nectarlink-ffi/check-bindings.py --update   # record a new surface
    python core/nectarlink-ffi/check-bindings.py --generated FILE.kt

It builds this crate for the host and its `uniffi-bindgen`, generates the
Kotlin bindings the way the Android build does (library mode, from the built
library), reduces them to a canonical form and compares its SHA-256 with the
recorded one. `--generated` reduces a file that is already generated instead
(for example the one under android/app/build/generated/java/).

The canonical form drops what moving code between the crate's modules changes
without changing the API, so that a split of lib.rs proves nothing changed:

  - UniFFI's API checksums, which hash each item's module path;
  - the order of declarations, which UniFFI sorts by module path. Lines are
    read as a tree by their indent, and siblings are sorted, except where
    order means something: the lines inside `( ... )` and `[ ... ]` (parameters,
    record fields, constructor calls), enum class entries and comments.
  - blank lines.

Everything else, names, types, parameter order, defaults and doc comments,
stays in. The canonical text is written next to the generated file, so two
runs can be compared with a diff to see what changed.
"""

import argparse
import hashlib
import json
import os
import platform
import re
import subprocess
import sys

CRATE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(CRATE))
RECORD = os.path.join(CRATE, "kotlin-bindings.sha256")
CHECKSUM = re.compile(r"(_checksum_\w+\(\) and 0xFFFF\) != )\d+")
# String and character literals, and a line comment, whose brackets don't count.
LITERALS = re.compile(r'"(?:\\.|[^"\\])*"|\'(?:\\.|[^\'\\])*\'|//.*')
# A line that carries on the statement before it rather than starting a new one.
CONTINUES = re.compile(r"^([})\]]|\{$|=|\.|\?:|->)")
# Annotation lines belong to the declaration after them, as comments do.
ANNOTATION = re.compile(r"^@[\w.]+(\(.*\))?$")


def lines_of(source):
    """(level, text, is_comment) per non-blank line; the level is the bracket depth.

    UniFFI's unformatted output isn't reliably indented, so nesting comes from
    brackets. A closing bracket that starts a line sits at its opener's level.
    """
    out, depth, in_comment = [], 0, False
    for raw in source.split("\n"):
        line = raw.strip()
        while line:
            if in_comment or line.startswith("/*"):
                end = line.find("*/")
                in_comment = end < 0
                comment, line = (line, "") if in_comment else (line[: end + 2], line[end + 2 :].strip())
                out.append((depth, comment, True))
                continue
            if line.startswith("//"):
                out.append((depth, line, True))
                break
            code = LITERALS.sub("", line)
            leading = len(code) - len(code.lstrip("})]"))
            out.append((depth - leading, line, bool(ANNOTATION.match(line))))
            depth += sum(code.count(c) for c in "{([") - sum(code.count(c) for c in "})]")
            break
    return out


def parse(lines, i, level):
    """Siblings at `level` from line i: each a list of segments [text, prefix?, children]."""
    nodes = []
    while i < len(lines):
        depth, line, prefix = lines[i]
        if depth < level:
            break
        if depth > level:
            if not nodes:
                nodes.append([["", False, []]])
            children, i = parse(lines, i, depth)
            nodes[-1][-1][2].extend(children)
            continue
        last = nodes[-1][-1] if nodes else None
        if last and not last[1] and not prefix and (CONTINUES.match(line) or last[0].endswith(("=", "->"))):
            nodes[-1].append([line, False, []])
        else:
            nodes.append([[line, prefix, []]])
        i += 1
    return nodes, i


def keeps_order(line):
    return line.endswith(("(", "[")) or line.startswith(("enum class ", "/*", "//"))


def render(nodes, ordered):
    """Each sibling as one string, its prefix comments and annotations included."""
    units, prefix = [], []
    for node in nodes:
        text = "\n".join(
            line + "".join("\n\t" + child.replace("\n", "\n\t") for child in render(children, keeps_order(line)))
            for line, _, children in node
        )
        if node[0][1] and len(node) == 1:
            prefix.append(text)
            continue
        units.append("\n".join(prefix + [text]))
        prefix = []
    units.extend(prefix)
    return units if ordered else sorted(units)


def canonical(source):
    lines = lines_of(CHECKSUM.sub(r"\1#", source.replace("\r\n", "\n")))
    nodes, end = parse(lines, 0, min((depth for depth, _, _ in lines), default=0))
    if end != len(lines):
        raise ValueError(f"unbalanced brackets near line {end + 1} of the generated bindings")
    return "\n".join(render(nodes, False)) + "\n"


def generate():
    """Builds the crate and its bindgen for the host; returns the generated .kt path."""
    cargo = os.environ.get("CARGO", "cargo")
    meta = json.loads(
        subprocess.run(
            [cargo, "metadata", "--format-version", "1", "--no-deps"],
            cwd=ROOT,
            check=True,
            capture_output=True,
        ).stdout
    )
    target = os.path.join(meta["target_directory"], "debug")
    subprocess.run(
        [cargo, "build", "--locked", "-p", "nectarlink-ffi", "--features", "bindgen", "--lib", "--bin", "uniffi-bindgen"],
        cwd=ROOT,
        check=True,
    )
    system = platform.system()
    library = {"Windows": "nectarlink_ffi.dll", "Darwin": "libnectarlink_ffi.dylib"}.get(system, "libnectarlink_ffi.so")
    bindgen = "uniffi-bindgen.exe" if system == "Windows" else "uniffi-bindgen"
    out = os.path.join(meta["target_directory"], "ffi-bindings")
    subprocess.run(
        [
            os.path.join(target, bindgen),
            "generate",
            "--library",
            os.path.join(target, library),
            "--language",
            "kotlin",
            "--no-format",
            "--out-dir",
            out,
        ],
        cwd=ROOT,
        check=True,
    )
    generated = [os.path.join(d, f) for d, _, files in os.walk(out) for f in files if f == "nectarlink_ffi.kt"]
    if len(generated) != 1:
        sys.exit(f"expected one nectarlink_ffi.kt under {out}, found {len(generated)}")
    return generated[0]


def recorded():
    try:
        with open(RECORD, encoding="utf-8") as f:
            return next((line.strip() for line in f if line.strip() and not line.startswith("#")), None)
    except FileNotFoundError:
        return None


def record(digest):
    try:
        with open(RECORD, encoding="utf-8") as f:
            header = [line for line in f if line.startswith("#")]
    except FileNotFoundError:
        header = []
    with open(RECORD, "w", encoding="utf-8", newline="\n") as f:
        f.writelines(header)
        f.write(digest + "\n")


def main(argv=None):
    parser = argparse.ArgumentParser(description="Checks the generated Kotlin bindings of nectarlink-ffi.")
    parser.add_argument("--update", action="store_true", help="record the current bindings as the expected ones")
    parser.add_argument("--generated", metavar="FILE", help="check this generated nectarlink_ffi.kt instead of building")
    args = parser.parse_args(argv)

    path = args.generated or generate()
    with open(path, encoding="utf-8") as f:
        text = canonical(f.read())
    digest = hashlib.sha256(text.encode("utf-8")).hexdigest()
    reduced = os.path.splitext(path)[0] + ".canonical.kt"
    with open(reduced, "w", encoding="utf-8", newline="\n") as f:
        f.write(text)

    if args.update:
        record(digest)
        print(f"Recorded {digest} in {os.path.relpath(RECORD, ROOT)}.")
        return 0
    expected = recorded()
    if digest == expected:
        print(f"The Kotlin bindings match the recorded ones ({digest}).")
        return 0
    print(f"The Kotlin bindings changed: {digest}, recorded {expected}.")
    print(f"The canonical form is in {reduced}; diff it with one from main to see what changed.")
    print("If the ffi surface changed on purpose, run")
    print("  python core/nectarlink-ffi/check-bindings.py --update")
    print("and commit kotlin-bindings.sha256 with the change.")
    return 1


if __name__ == "__main__":
    sys.exit(main())
