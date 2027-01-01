# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""Check that an Android package carries the licenses its Licenses page shows.

    check_android_notices.py <app.apk | bundle.aab>...

Each needs our own licenses with where the source is, the fonts and icons, the libraries
and the Rust crates (`BundleNotices` in android/app/build.gradle.kts), every one with a
text, and in REQUIRED the words those texts must have."""

import json
import sys
import zipfile
from collections import Counter

SOURCE = "https://github.com/offhive/nectarlink"
PARTS = ("app", "asset", "library", "crate")
REQUIRED = {
    "NectarLink": (
        "GNU GENERAL PUBLIC LICENSE",
        "Version 3, 29 June 2007",
        "Additional permission under GNU GPL version 3, section 7",
    ),
    "NectarLink core": ("Mozilla Public License Version 2.0",),
    "Figtree": ("SIL OPEN FONT LICENSE",),
    "Material Symbols Rounded": ("Apache License",),
    "org.jetbrains.kotlin:kotlin-stdlib": ("Apache License",),
    "com.github.MuntashirAkon.spake2-java:spake2-android": (
        "GNU LESSER GENERAL PUBLIC LICENSE",
        "GNU GENERAL PUBLIC LICENSE",
    ),
    "iroh": ("Permission is hereby granted",),
}


def problems(package):
    """What's wrong with `package`'s licenses, and how many entries each part has."""
    with zipfile.ZipFile(package) as archive:
        names = set(archive.namelist())
        folder = next((f for f in ("assets/licenses/", "base/assets/licenses/") if f + "index.json" in names), None)
        if folder is None or folder + "texts.txt" not in names:
            return ["it has no licenses (assets/licenses)"], Counter()
        index = json.loads(archive.read(folder + "index.json"))
        texts = archive.read(folder + "texts.txt")

    found = []
    places = index["texts"]
    for number, (offset, length) in enumerate(places):
        if length <= 0 or offset < 0 or offset + length > len(texts):
            return [f"license text {number} isn't in texts.txt"], Counter()
    by_name = {}
    for entry in index["entries"]:
        if not entry["license"] or not entry["texts"]:
            found.append(f"{entry['name']} has no license text")
        by_name.setdefault(entry["name"], []).extend(entry["texts"])
    counts = Counter(entry["part"] for entry in index["entries"])
    found += [f"nothing is listed as {part!r}" for part in PARTS if not counts[part]]
    if not any(e["name"] == "NectarLink" and e["url"] == SOURCE for e in index["entries"]):
        found.append(f"it doesn't say that the source is at {SOURCE}")
    for name, words in REQUIRED.items():
        if name not in by_name:
            found.append(f"{name} isn't listed")
            continue
        body = "\n".join(texts[places[n][0] : sum(places[n])].decode("utf-8") for n in by_name[name])
        found += [f"{name}'s license doesn't say {word!r}" for word in words if word not in body]
    return found, counts


def main(packages):
    if not packages:
        print(__doc__, file=sys.stderr)
        return 2
    failed = False
    for package in packages:
        found, counts = problems(package)
        for problem in found:
            print(f"error: {package}: {problem}")
        failed = failed or bool(found)
        if not found:
            print(f"{package}: licenses of {counts['library']} libraries and {counts['crate']} Rust crates")
    return int(failed)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
