# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""Checks that the desktop app's QML still lays out in a right-to-left language.

    python scripts/check-qml-mirroring.py             # the app's QML
    python scripts/check-qml-mirroring.py --self-test

Arabic mirrors every window (LayoutMirroring), which flips anchors but not
`x`. An item placed by `x`, or left at x 0, stays where it is, while a sibling
anchored beside it (`anchors.left: icon.right`) flips to its other side: off
the window's edge, or squeezed to nothing. That emptied the main window when the
rail stayed on the left and the pages, anchored to it, collapsed (#1251).

So an item that a sibling anchors beside must be placed by anchors too, be
centred, or work out its `x` for both directions (its binding names
LayoutMirroring or rtl). Exits 1 and prints each one that isn't.
"""

import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
QML = os.path.join(ROOT, "desktop", "app", "qml")

OBJECT = re.compile(r"^\s*(?:[A-Za-z_][\w.]*\s*:\s*)?([A-Z][\w.]*)\s*\{(.*)$")
PROPERTY = re.compile(r"^\s*(?:readonly\s+)?(?:property\s+\S+\s+)?([a-zA-Z_][\w.]*)\s*:\s*(.*)$")
SIDE_REF = re.compile(r"\b([a-zA-Z_]\w*)\.(?:left|right)\b")
PLACED = ("anchors.left", "anchors.right", "anchors.horizontalCenter", "anchors.fill", "anchors.centerIn")
MIRROR_AWARE = re.compile(r"LayoutMirroring|\brtl\b", re.IGNORECASE)
CENTRED = re.compile(r"-\s*(?:\w+\.)?(?:width|implicitWidth)\s*\)\s*/\s*2")
NOT_PROPERTIES = ("function ", "if ", "if(", "else", "return", "for ", "const ", "let ", "var ", "case ")


def strip(line):
    """The line without its // comment, and with its strings emptied."""
    out = []
    quote = None
    i = 0
    while i < len(line):
        c = line[i]
        if quote:
            if c == "\\":
                i += 2
                continue
            if c == quote:
                quote = None
                out.append(c)
            i += 1
            continue
        if c in "\"'`":
            quote = c
            out.append(c)
            i += 1
            continue
        if line.startswith("//", i):
            break
        out.append(c)
        i += 1
    return "".join(out)


def statements(text):
    """`a: 1; b: 2` split at its top-level semicolons."""
    out, depth, start = [], 0, 0
    for i, c in enumerate(text):
        if c in "([{":
            depth += 1
        elif c in ")]}":
            depth -= 1
        elif c == ";" and depth == 0:
            out.append(text[start:i])
            start = i + 1
    out.append(text[start:])
    return [s for s in (s.strip() for s in out) if s]


class Obj:
    def __init__(self, line, parent):
        self.line = line
        self.parent = parent
        self.props = {}

    def add(self, text, number):
        for statement in statements(text):
            if statement.startswith(NOT_PROPERTIES):
                continue
            prop = PROPERTY.match(statement)
            if prop:
                self.props.setdefault(prop.group(1), (prop.group(2), number))

    def ancestors(self):
        node = self.parent
        while node:
            yield node
            node = node.parent


def parse(text):
    """The file's objects, each with its properties (a value's first line)."""
    objects = []
    stack = []  # an Obj for an object's braces, None for any other block
    for number, raw in enumerate(text.splitlines(), 1):
        line = strip(raw)
        owner = next((o for o in reversed(stack) if o is not None), None)
        match = OBJECT.match(line)
        if match:
            obj = Obj(number, owner)
            objects.append(obj)
            rest = match.group(2)
            if rest.count("}") > rest.count("{"):  # all on one line
                obj.add(rest[: rest.rfind("}")], number)
                continue
            stack.append(obj)
            obj.add(rest, number)
            line = rest
        elif owner is not None and stack and stack[-1] is owner:
            owner.add(line, number)
        opens, closes = line.count("{"), line.count("}")
        for _ in range(max(0, opens - closes)):
            stack.append(None)
        for _ in range(max(0, closes - opens)):
            if stack:
                stack.pop()
    return objects


def placed_for_both(obj):
    if any(name in obj.props for name in PLACED):
        return True
    x = obj.props.get("x")
    return x is not None and bool(MIRROR_AWARE.search(x[0]) or CENTRED.search(x[0]))


def problems(path, text):
    objects = parse(text)
    by_id = {obj.props["id"][0].strip(): obj for obj in objects if "id" in obj.props}
    out = []
    for obj in objects:
        for side in ("anchors.left", "anchors.right"):
            if side not in obj.props:
                continue
            value, number = obj.props[side]
            for target_id in SIDE_REF.findall(value):
                target = by_id.get(target_id)
                if target is None or target is obj or target in obj.ancestors():
                    continue
                if not placed_for_both(target):
                    out.append(
                        f"{path}:{number}: {side} follows {target_id} (line {target.line}), which "
                        f"stays put in a right-to-left language: anchor it, centre it, or mirror its x"
                    )
    return out


SELF_TEST_BROKEN = """
Item {
    Rectangle {
        id: rail
        width: 80
    }
    Item {
        anchors.left: rail.right
        anchors.right: parent.right
    }
    Item { id: icon; x: 12; y: 12 }
    Txt { anchors.left: icon.right }
}
"""

SELF_TEST_FINE = """
Item {
    Rectangle {
        id: rail
        anchors.left: parent.left // follows the language
        width: 80
    }
    Item {
        anchors.left: rail.right
        anchors.right: parent.right
    }
    Item { id: icon; x: LayoutMirroring.enabled ? parent.width - width - 12 : 12 }
    Txt { anchors.left: icon.right }
    Item {
        id: middle
        x: Math.round((parent.width - width) / 2)
    }
    Txt { anchors.right: middle.left }
    Item {
        id: outer
        function f() { if (a) { return 1 } }
        Txt { anchors.left: outer.left }
    }
}
"""


def self_test():
    found = problems("broken.qml", SELF_TEST_BROKEN)
    assert len(found) == 2, found
    assert "follows rail" in found[0] and "broken.qml:8:" in found[0], found
    assert "follows icon" in found[1], found
    fine = problems("fine.qml", SELF_TEST_FINE)
    assert fine == [], fine
    print("check-qml-mirroring: self-test passed")


def main():
    if "--self-test" in sys.argv[1:]:
        self_test()
        return 0
    found = []
    for folder, dirs, files in os.walk(QML):
        dirs.sort()
        for name in sorted(files):
            if name.endswith(".qml"):
                path = os.path.join(folder, name)
                with open(path, encoding="utf-8") as f:
                    found += problems(os.path.relpath(path, ROOT).replace(os.sep, "/"), f.read())
    for line in found:
        print(line)
    if found:
        print(f"{len(found)} item(s) won't mirror in a right-to-left language", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
