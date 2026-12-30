#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""Packs the Plasma widget into a .plasmoid, which is a zip of package/.

    python3 desktop/plasma/pack.py                  # dist/Nectarlink-<version>-plasma.plasmoid
    python3 desktop/plasma/pack.py --out FOLDER
    python3 desktop/plasma/pack.py --check          # only says whether it's well-formed

Translations in po/<language>.po go in with it; that needs gettext's msgfmt.
The same files always give the same .plasmoid.
"""

import argparse
import json
import re
import subprocess
import sys
import xml.etree.ElementTree as ET
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
PACKAGE = HERE / "package"
NEEDED = [
    "metadata.json",
    "contents/ui/main.qml",
    "contents/config/main.xml",
    "contents/config/config.qml",
    "contents/code/agent.sh",
]
LICENSE = "SPDX-License-Identifier: GPL-3.0-or-later"
# Text that shows other people's words says it's plain. A Label or Heading
# left alone turns `<b>` into bold, and more.
SHOWS_TEXT = re.compile(r"^(\s*)[\w.]*\b(?:Label|Heading|Text) \{$(.*?)^\1\}", re.MULTILINE | re.DOTALL)


def app_version():
    manifest = (HERE.parents[1] / "Cargo.toml").read_text(encoding="utf-8")
    return re.search(r'^version = "([^"]+)"', manifest, re.MULTILINE)[1]


def metadata():
    return json.loads((PACKAGE / "metadata.json").read_text(encoding="utf-8"))


def problems():
    """What would keep the package from installing or working, one line each."""
    found = [f"{name} is missing" for name in NEEDED if not (PACKAGE / name).is_file()]
    if found:
        return found
    try:
        about = metadata()
    except ValueError as e:
        return [f"metadata.json: {e}"]
    if about.get("KPackageStructure") != "Plasma/Applet":
        found.append("metadata.json: KPackageStructure isn't Plasma/Applet")
    if not about.get("X-Plasma-API-Minimum-Version", "").startswith("6."):
        found.append("metadata.json: X-Plasma-API-Minimum-Version isn't Plasma 6")
    for key in ("Id", "Name", "Version", "License", "Icon"):
        if not about.get("KPlugin", {}).get(key):
            found.append(f"metadata.json: KPlugin has no {key}")
    version = about.get("KPlugin", {}).get("Version")
    if version != app_version():
        found.append(f"metadata.json: version {version}, Cargo.toml {app_version()}: run .github/scripts/set-version.sh")

    settings = set()
    try:
        tree = ET.parse(PACKAGE / "contents/config/main.xml")
        settings = {entry.get("name") for entry in tree.iter("{http://www.kde.org/standards/kcfg/1.0}entry")}
    except ET.ParseError as e:
        found.append(f"contents/config/main.xml: {e}")

    for path in sorted(PACKAGE.rglob("*")):
        if not path.is_file() or path.suffix == ".json":
            continue
        name = path.relative_to(PACKAGE).as_posix()
        text = path.read_bytes().decode("utf-8")
        if LICENSE not in "\n".join(text.splitlines()[:3]):
            found.append(f"{name}: no license header")
        if "\r" in text:
            found.append(f"{name}: Windows line ends")
        for used in re.findall(r"(?:Plasmoid\.configuration\.|\bcfg_)(\w+)", text):
            if used not in settings and used.removesuffix("Default") not in settings:
                found.append(f"{name}: {used} isn't in contents/config/main.xml")
        for block in SHOWS_TEXT.finditer(text):
            if "textFormat: Text.PlainText" not in block[2]:
                line = text.count("\n", 0, block.start()) + 1
                found.append(f"{name}:{line}: text without textFormat: Text.PlainText")
    return found


def translations():
    """(place in the package, compiled catalogue) for each language."""
    domain = f"plasma_applet_{metadata()['KPlugin']['Id']}"
    for po in sorted((HERE / "po").glob("*.po")):
        done = subprocess.run(["msgfmt", "--check", "-o", "-", str(po)], check=True, stdout=subprocess.PIPE)
        yield f"contents/locale/{po.stem}/LC_MESSAGES/{domain}.mo", done.stdout


def pack(out):
    files = {p.relative_to(PACKAGE).as_posix(): p.read_bytes() for p in PACKAGE.rglob("*") if p.is_file()}
    files.update(translations())
    out.mkdir(parents=True, exist_ok=True)
    target = out / f"Nectarlink-{metadata()['KPlugin']['Version']}-plasma.plasmoid"
    with zipfile.ZipFile(target, "w", zipfile.ZIP_DEFLATED) as archive:
        for name in sorted(files):
            entry = zipfile.ZipInfo(name, (1980, 1, 1, 0, 0, 0))
            entry.compress_type = zipfile.ZIP_DEFLATED
            entry.create_system = 3
            entry.external_attr = 0o100644 << 16
            archive.writestr(entry, files[name])
    return target


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--check", action="store_true", help="only check the package")
    parser.add_argument("--out", type=Path, default=HERE.parents[1] / "dist", help="folder for the .plasmoid")
    args = parser.parse_args()
    found = problems()
    for problem in found:
        print(problem, file=sys.stderr)
    if found:
        return 1
    print("The Plasma widget is well-formed." if args.check else pack(args.out))
    return 0


if __name__ == "__main__":
    sys.exit(main())
