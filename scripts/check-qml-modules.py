# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""Checks a packaged app's QML modules have everything they import.

The packages ship only the QML modules the app loads. A module left out
shows only at run time, as a page or dialog that doesn't open, and no linker
check sees it. This reads the app's own imports and each module's qmldir
(its imports, dependencies and plugin) and the QML files it carries, and
fails if any of them is missing. Every module in the folder is checked, not
only the ones the app reaches: a module that ships has to load.

  check-qml-modules.py --qml DIR --os windows|linux|macos [--plugins DIR]...
                       [--app-qml DIR] [--require MODULE]... [--linked MODULE]...

--os: the modules that OS's package needs beyond the app's imports: those
QtQuick.Dialogs' own dialog loads from QML compiled into Qt, in the Controls
style it draws with there. --plugins: folders that hold QML plugins outside
their modules (macOS's Contents/PlugIns/quick). --require: more modules. --linked: modules whose
library the app links, which load without their plugin.
"""

import argparse
import re
import sys
from pathlib import Path

# Built into the QML engine: no folder needed.
BUILTIN = {"QML"}
IMPORT = re.compile(r"^\s*import\s+([A-Za-z_][\w.]*)", re.MULTILINE)
APP_MODULE = "app.nectarlink"

# What QtQuick.Dialogs' own dialog (drawn when the system's can't be) needs:
# Controls in the style it uses on each OS, the folder model of its file list.
# Windows names Basic (build.rs), Linux has Fusion and macOS its own style.
DIALOG = ["QtQuick.Controls", "QtQuick.Controls.impl", "QtQuick.Controls.Basic",
          "QtQuick.Controls.Basic.impl", "Qt.labs.folderlistmodel"]
REQUIRED = {
    "windows": DIALOG,
    "linux": DIALOG + ["QtQuick.Controls.Fusion", "QtQuick.Controls.Fusion.impl"],
    "macos": DIALOG + ["QtQuick.Controls.macOS", "QtQuick.Controls.macOS.impl",
                       "QtQuick.Controls.Fusion", "QtQuick.Controls.Fusion.impl"],
}


def qml_imports(text):
    """The modules a QML file imports (not folders or JavaScript files)."""
    return set(IMPORT.findall(text))


def module_dir(qml_root, module):
    return qml_root.joinpath(*module.split("."))


def module_qml_files(directory):
    """The QML files a module carries, not those of modules inside it or of
    file selectors (+Material/...), which load only with that style."""
    for path in sorted(directory.rglob("*.qml")):
        parts = path.relative_to(directory).parts[:-1]
        if any(p.startswith("+") for p in parts):
            continue
        nested = directory
        inside_other = False
        for part in parts:
            nested = nested / part
            if (nested / "qmldir").is_file():
                inside_other = True
                break
        if not inside_other:
            yield path


def parse_qmldir(path):
    """(name, required modules, plugin names) from a qmldir."""
    name = None
    required = set()
    plugins = []
    for raw in path.read_text(encoding="utf-8", errors="replace").splitlines():
        words = raw.split()
        if not words or words[0].startswith("#"):
            continue
        if words[0] == "module" and len(words) > 1:
            name = words[1]
        elif words[0] in ("import", "depends") and len(words) > 1:
            required.add(words[1])
        elif words[:2] == ["default", "import"] and len(words) > 2:
            required.add(words[2])
        elif words[0] == "plugin" and len(words) > 1:
            plugins.append(words[1])
        elif words[:2] == ["optional", "plugin"] and len(words) > 2:
            plugins.append(words[2])
        # "optional import" names a module that may be missing.
    return name, required, plugins


def plugin_present(name, places):
    files = (f"lib{name}.so", f"{name}.dll", f"lib{name}.dylib")
    return any((place / f).is_file() for place in places for f in files)


def check(qml_root, plugin_dirs, app_qml, required, linked=()):
    problems = []
    wanted = {}  # module -> who needs it
    for module in required:
        wanted.setdefault(module, "QtQuick.Dialogs' own dialog")
    if app_qml:
        for path in sorted(app_qml.rglob("*.qml")):
            for module in qml_imports(path.read_text(encoding="utf-8", errors="replace")):
                if module != APP_MODULE:
                    wanted.setdefault(module, f"the app ({path.relative_to(app_qml)})")
    present = sorted(p.parent for p in qml_root.rglob("qmldir"))
    for directory in present:
        module = ".".join(directory.relative_to(qml_root).parts)
        wanted.setdefault(module, "the package (it ships)")

    queue = list(wanted)
    checked = set()
    while queue:
        module = queue.pop()
        if module in checked or module in BUILTIN:
            continue
        checked.add(module)
        directory = module_dir(qml_root, module)
        qmldir = directory / "qmldir"
        if not qmldir.is_file():
            problems.append(f"{module}, which {wanted[module]} imports, isn't there")
            continue
        name, needs, plugins = parse_qmldir(qmldir)
        if name and name != module:
            problems.append(f"{qmldir} says it's {name}, in {module}'s folder")
        for plugin in plugins:
            if module not in linked and not plugin_present(plugin, [directory, *plugin_dirs]):
                problems.append(f"{module}'s plugin {plugin} isn't there")
        for path in module_qml_files(directory):
            needs |= qml_imports(path.read_text(encoding="utf-8", errors="replace"))
        for need in sorted(needs):
            if need not in wanted:
                wanted[need] = module
            queue.append(need)
    return problems, checked


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--qml", required=True, type=Path, help="the package's QML folder")
    parser.add_argument("--os", required=True, choices=sorted(REQUIRED))
    parser.add_argument("--plugins", action="append", default=[], type=Path)
    parser.add_argument("--app-qml", type=Path, help="the app's QML sources")
    parser.add_argument("--require", action="append", default=[])
    parser.add_argument("--linked", action="append", default=[])
    args = parser.parse_args()
    if not args.qml.is_dir():
        sys.exit(f"error: {args.qml} isn't a folder")
    required = REQUIRED[args.os] + args.require
    problems, checked = check(args.qml, args.plugins, args.app_qml, required, args.linked)
    if problems:
        print(f"error: the QML modules in {args.qml} are incomplete:", file=sys.stderr)
        for problem in problems:
            print(f"  {problem}", file=sys.stderr)
        sys.exit(1)
    print(f"QML modules complete: {len(checked)} checked in {args.qml}")


if __name__ == "__main__":
    main()
