# SPDX-License-Identifier: GPL-3.0-or-later
"""Checks that desktop/app/build.rs lists every .qml file under desktop/app/qml,
each once, and nothing else.

    python scripts/check-qml-files.py

build.rs names the app's QML files one by one (`QML` and `QML_SINGLETONS`), so a
new file that isn't added there is left out of the app, and a listed file that
was moved or deleted breaks the build. Exits 1 and prints each difference.
"""

import os
import re
import sys
from collections import Counter

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
APP = os.path.join(ROOT, "desktop", "app")
LIST = re.compile(r"^const (QML\w*): &\[&str\]\s*=(.*?)\];", re.MULTILINE | re.DOTALL)
STRING = re.compile(r'"([^"\\]*)"')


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
    print(f"desktop/app/build.rs lists all {len(files)} QML files.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
