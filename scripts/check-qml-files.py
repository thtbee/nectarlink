# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""Checks that desktop/app/build.rs lists every .qml file under desktop/app/qml,
each once, and nothing else. Also that the QML tests give every
waitForRendering() a limit, and that no property's name is taken for a handler.

    python scripts/check-qml-files.py

build.rs names the app's QML files one by one (`QML` and `QML_SINGLETONS`), so a
new file that isn't added there is left out of the app, and a listed file that
was moved or deleted breaks the build. waitForRendering(item) waits 5 s when
nothing is left to draw, without failing, so a test that forgets the limit is
only slow. A property `onHoney` beside one called `honey` keeps its type's
default, black for a color: QML reads its binding as a handler. Exits 1 and prints each problem.
"""

import os
import re
import sys
from collections import Counter

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
APP = os.path.join(ROOT, "desktop", "app")
LIST = re.compile(r"^const (QML\w*): &\[&str\]\s*=(.*?)\];", re.MULTILINE | re.DOTALL)
STRING = re.compile(r'"([^"\\]*)"')
PROPERTY = re.compile(r"^\s*(?:(?:readonly|required|default)\s+)*property\s+[\w<>.]+\s+(\w+)", re.MULTILINE)
UNLIMITED_WAIT = re.compile(r"waitForRendering\((?:[^,()]|\([^()]*\))+\)")


def listed(build_rs):
    """The paths build.rs lists, by list name (relative to desktop/app)."""
    lists = {name: STRING.findall(body) for name, body in LIST.findall(build_rs)}
    if "QML" not in lists or "QML_SINGLETONS" not in lists:
        raise ValueError("couldn't find the QML and QML_SINGLETONS lists in desktop/app/build.rs")
    return lists


def on_disk():
    found = []
    for folder, dirs, files in os.walk(os.path.join(APP, "qml")):
        dirs.sort()
        for name in sorted(files):
            if name.endswith(".qml"):
                found.append(os.path.relpath(os.path.join(folder, name), APP).replace(os.sep, "/"))
    return found


def problems(lists, files):
    paths = [path for name in sorted(lists) for path in lists[name]]
    out = [f"listed twice: {path}" for path, n in sorted(Counter(paths).items()) if n > 1]
    out += [f"not a .qml file under qml/: {path}" for path in paths if not re.match(r"^qml/.+\.qml$", path)]
    out += [f"listed, but there's no such file: {path}" for path in sorted(set(paths) - set(files))]
    out += [f"not listed in build.rs: {path}" for path in sorted(set(files) - set(paths))]
    return out


def unlimited_waits():
    """`file:line` of each waitForRendering() in the QML tests without a limit."""
    found = []
    tests = os.path.join(APP, "tests", "qml")
    for folder, dirs, files in os.walk(tests):
        dirs.sort()
        for name in sorted(files):
            if not name.endswith(".qml"):
                continue
            path = os.path.join(folder, name)
            with open(path, encoding="utf-8") as f:
                for number, line in enumerate(f, 1):
                    if UNLIMITED_WAIT.search(line.split("//")[0]):
                        found.append(f"{os.path.relpath(path, ROOT).replace(os.sep, '/')}:{number}")
    return found


def handler_names(files):
    """`file: property` of each onX that has a property x beside it."""
    found = []
    for path in files:
        with open(os.path.join(APP, path), encoding="utf-8") as f:
            names = set(PROPERTY.findall(f.read()))
        found += [f"{path}: {name}" for name in sorted(names)
                  if re.match(r"on[A-Z]", name) and name[2].lower() + name[3:] in names]
    return found


def main():
    with open(os.path.join(APP, "build.rs"), encoding="utf-8") as f:
        build_rs = f.read()
    try:
        lists = listed(build_rs)
    except ValueError as e:
        print(e)
        return 1
    files = on_disk()
    found = problems(lists, files)
    for problem in found:
        print(f"  {problem}")
    if found:
        print("desktop/app/build.rs and desktop/app/qml/ don't match: add or remove the paths in build.rs.")
        return 1
    waits = unlimited_waits()
    for wait in waits:
        print(f"  {wait}")
    if waits:
        print("Give these a limit, waitForRendering(item, 500): without one they wait 5 s when nothing is drawn.")
        return 1
    handlers = handler_names(files)
    for handler in handlers:
        print(f"  {handler}")
    if handlers:
        print("Give these properties another name: beside a property x, QML takes onX for a handler.")
        return 1
    print(f"desktop/app/build.rs lists all {len(files)} QML files.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
