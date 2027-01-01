#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""Packs the Plasma widget into a .plasmoid, which is a zip of package/.

    python3 desktop/plasma/pack.py                  # dist/Nectarlink-<version>-plasma.plasmoid
    python3 desktop/plasma/pack.py --out FOLDER
    python3 desktop/plasma/pack.py --check          # only says whether it's well-formed
    python3 desktop/plasma/pack.py --unpacked FOLDER   # the same files in a folder, for the packages

Translations in po/<language>.po go in with it, compiled here: no gettext needed.
The same files always give the same .plasmoid.
"""

import argparse
import ast
import json
import re
import struct
import sys
import xml.etree.ElementTree as ET
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
PACKAGE = HERE / "package"
PO = HERE / "po"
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

# A text for translating, in QML: which function, and its words up to the first
# argument that isn't one.
TRANSLATED = re.compile(r'\bi18n(c?p?)\(\s*((?:"(?:[^"\\]|\\.)*"\s*,?\s*)+)')
STRING = re.compile(r'"(?:[^"\\]|\\.)*"')
PLACEHOLDER = re.compile(r"%\d")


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
    return found + translation_problems()


def app_languages():
    """The languages the app offers, without English."""
    source = (HERE.parent / "app/src/i18n.rs").read_text(encoding="utf-8")
    listed = source.split("pub const LANGUAGES:", 1)[1].split("];", 1)[0]
    return [code for code in re.findall(r'\(\s*"([^"]*)"\s*,', listed) if code not in ("", "en")]


def texts():
    """(context, text, plural) of everything the widget says."""
    found = set()
    for path in PACKAGE.rglob("*.qml"):
        for kind, words in TRANSLATED.findall(path.read_text(encoding="utf-8")):
            words = [ast.literal_eval(word) for word in STRING.findall(words)]
            context = words.pop(0) if "c" in kind else None
            found.add((context, words[0], words[1] if "p" in kind else None))
    return found


def read_po(path, template=False):
    """{(context, text, plural): [translation, one for each plural form]}, the header under (None, "", None)."""
    entries = {}
    entry, last = {}, None

    def keep():
        if "msgid" in entry:
            key = (entry.get("msgctxt"), entry["msgid"], entry.get("msgid_plural"))
            if key in entries:
                raise ValueError(f"{key[1]!r} is there twice")
            forms = sorted((k for k in entry if k.startswith("msgstr")), key=lambda k: int(k[7:-1] or 0))
            entries[key] = [entry[form] for form in forms]
        entry.clear()

    for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        line = line.strip()
        if not line or line.startswith("#"):
            if line.startswith("#,") and "fuzzy" in line and not template:
                raise ValueError(f"line {number}: marked fuzzy")
            continue
        match = re.fullmatch(r'(?:(msgctxt|msgid|msgid_plural|msgstr(?:\[\d+\])?)\s+)?("(?:[^"\\]|\\.)*")', line)
        if not match or not (match[1] or last):
            raise ValueError(f"line {number}: can't be read")
        if match[1]:
            if match[1] == "msgctxt" or (match[1] == "msgid" and "msgid" in entry):
                keep()
            last = match[1]
            entry[last] = ""
        entry[last] += ast.literal_eval(match[2])
    keep()
    return entries


def translation_problems():
    """What's missing or wrong in po/, one line each."""
    languages, wanted = set(app_languages()), texts()
    there = {path.stem for path in PO.glob("*.po")}
    found = [f"po/{code}.po is missing: the app has that language" for code in sorted(languages - there)]
    found += [f"po/{code}.po: the app doesn't have that language" for code in sorted(there - languages)]
    described = metadata().get("KPlugin", {})
    found += [f"metadata.json: no Description[{code}]" for code in sorted(languages) if not described.get(f"Description[{code}]")]
    for path in [*sorted(PO.glob("*.po")), *sorted(PO.glob("*.pot"))]:
        name, template = f"po/{path.name}", path.suffix == ".pot"
        try:
            # The template's header is marked fuzzy, as gettext writes it.
            entries = read_po(path, template)
        except (ValueError, SyntaxError) as e:
            found.append(f"{name}: {e}")
            continue
        header = "".join(entries.pop((None, "", None), []))
        found += [f"{name}: {key[1]!r} is missing: run messages.sh" for key in sorted(wanted - set(entries), key=str)]
        found += [f"{name}: {key[1]!r} isn't in the widget: run messages.sh" for key in sorted(set(entries) - wanted, key=str)]
        if template:
            continue
        forms = re.search(r"^Plural-Forms: nplurals=(\d+); plural=.+;$", header, re.MULTILINE)
        if not forms or "charset=UTF-8" not in header or f"Language: {path.stem}\n" not in header:
            found.append(f"{name}: its header lacks the language, UTF-8 or the plural forms")
            continue
        for (_, text, plural), translated in entries.items():
            if len(translated) != (int(forms[1]) if plural is not None else 1) or not all(translated):
                found.append(f"{name}: {text!r} isn't translated")
            elif any(set(PLACEHOLDER.findall(form)) != set(PLACEHOLDER.findall(text)) for form in translated):
                found.append(f"{name}: {text!r} has other placeholders")
    return found


def compiled(entries):
    """A gettext catalogue (.mo) with these entries."""
    texts = {}
    for (context, text, plural), translated in entries.items():
        key = (f"{context}\4" if context is not None else "") + text + (f"\0{plural}" if plural is not None else "")
        texts[key.encode("utf-8")] = "\0".join(translated).encode("utf-8")
    # gettext looks a text up by halves, so they're in order.
    keys = sorted(texts)
    lengths, words = [], b""
    start = 28 + 16 * len(keys)
    for word in keys + [texts[key] for key in keys]:
        lengths += [len(word), start + len(words)]
        words += word + b"\0"
    head = struct.pack("<7I", 0x950412DE, 0, len(keys), 28, 28 + 8 * len(keys), 0, start)
    return head + struct.pack(f"<{len(lengths)}I", *lengths) + words


def translations():
    """(place in the package, compiled catalogue) for each language.

    Plasma hands contents/locale to gettext for a widget's own domain
    (libplasma's pluginloader.cpp, and KCatalog::catalogLocaleDir in KI18n)."""
    domain = f"plasma_applet_{metadata()['KPlugin']['Id']}"
    for po in sorted(PO.glob("*.po")):
        yield f"contents/locale/{po.stem}/LC_MESSAGES/{domain}.mo", compiled(read_po(po))


def contents():
    """{place in the package: bytes} of all of it."""
    files = {p.relative_to(PACKAGE).as_posix(): p.read_bytes() for p in PACKAGE.rglob("*") if p.is_file()}
    files.update(translations())
    return files


def unpack(out):
    for name, data in contents().items():
        target = out / name
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(data)
    return out


def pack(out):
    files = contents()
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
    parser.add_argument("--unpacked", type=Path, metavar="FOLDER", help="write the files here, not a .plasmoid")
    args = parser.parse_args()
    found = problems()
    for problem in found:
        print(problem, file=sys.stderr)
    if found:
        return 1
    if args.check:
        print("The Plasma widget is well-formed.")
    else:
        print(unpack(args.unpacked) if args.unpacked else pack(args.out))
    return 0


if __name__ == "__main__":
    sys.exit(main())
