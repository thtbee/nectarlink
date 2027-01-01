#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""Checks the iPhone app for what the App Store refuses, so it can't slip in unnoticed.

    python3 ios/scripts/check-ios-store-build.py <NectarLink.app>

Reads the release build, as ios/scripts/archive.sh archives it: the app and each extension
in it. Needs a Mac, for `nm`, `otool` and `assetutil`. It checks:

- only the background modes in BACKGROUND_MODES;
- every reason iOS shows when it asks for something (`NS…UsageDescription`) is there in
  every language of the app;
- the texts name no other phone system or its stores;
- no update feed, download or donation address in the programs, and nothing of the
  screens' test data;
- no private frameworks, and none of the private calls iroh can use;
- a privacy manifest in each part, with a reason for every kind of call Apple wants one for;
- the versions of all parts are the same, and it's built for iPhones only;
- the color the app opens on is in it: without it iOS shows plain white or black.

What it can't see: private calls made by name while the app runs. Apple's own check, when a
build is uploaded, looks for those too.
"""

import argparse
import json
import plistlib
import re
import subprocess
import sys
from pathlib import Path

LANGUAGES = {
    "ar", "de", "en", "es", "fa", "fr", "id", "ja", "ko", "pl", "pt-BR", "ru", "tr", "uk", "vi", "zh-Hans", "zh-Hant",
}
IDENTIFIERS = {
    "NectarLink.app": "app.nectarlink",
    "NectarLinkShare.appex": "app.nectarlink.share",
    "NectarLinkWidgets.appex": "app.nectarlink.widgets",
}

# Each arrives with the feature that needs it, and App Review asks what it's for (2.5.4).
BACKGROUND_MODES = {
    # What a PC plays on the iPhone goes on in a small window over other apps (Features/Watch).
    "audio",
    # A PC backs up new photos now and then while the iPhone charges (Platform/Backup).
    "processing",
    # Showing the screen on a PC goes on while another app is open (iOS 27, Features/Mirror).
    "screen-capture",
    # A PC wakes the app when something waits for it (App/Doorbell).
    "bluetooth-central",
}

# Guideline 2.3.10.
OTHER_SYSTEMS = re.compile(r"\b(Android|Google Play|F-Droid|HarmonyOS|APK)\b", re.I)

# Guidelines 2.5.2 (the app never updates itself) and 3.1.1 (no way to pay outside).
# The repository moved from the first to the second, and GitHub answers for both.
PROJECTS = [b"thtbee/nectarlink", b"offhive/nectarlink"]
ADDRESSES = [
    *(b"github.com/" + project + b"/releases" for project in PROJECTS),
    *(b"api.github.com/repos/" + project + b"/releases" for project in PROJECTS),
    *(b"raw.githubusercontent.com/" + project + b"/channels" for project in PROJECTS),
    b"buymeacoffee.com",
    b"ko-fi.com",
    b"github.com/sponsors",
]
# Only debug builds know these.
TEST_HOOKS = [b"-nl-ui-test", b"-nl-files"]
# iroh's "fast-apple-datapath" looks these up by name.
PRIVATE_CALLS = [b"sendmsg_x", b"recvmsg_x"]

# The calls Apple wants a reason for, by the category it's declared under.
# https://developer.apple.com/documentation/bundleresources/describing-use-of-required-reason-api
REASON_NEEDED = {
    "NSPrivacyAccessedAPICategoryFileTimestamp": {
        "_stat", "_fstat", "_lstat", "_fstatat", "_getattrlist", "_getattrlistbulk", "_fgetattrlist", "_getattrlistat",
        "_NSFileCreationDate", "_NSFileModificationDate", "_NSURLContentModificationDateKey", "_NSURLCreationDateKey",
    },
    "NSPrivacyAccessedAPICategorySystemBootTime": {"_mach_absolute_time"},
    "NSPrivacyAccessedAPICategoryDiskSpace": {
        "_statfs", "_statvfs", "_fstatfs", "_fstatvfs", "_NSFileSystemFreeSize", "_NSFileSystemSize",
        "_NSURLVolumeAvailableCapacityKey", "_NSURLVolumeAvailableCapacityForImportantUsageKey",
        "_NSURLVolumeAvailableCapacityForOpportunisticUsageKey", "_NSURLVolumeTotalCapacityKey",
    },
    "NSPrivacyAccessedAPICategoryUserDefaults": {"_OBJC_CLASS_$_NSUserDefaults"},
}


def plist(path):
    with open(path, "rb") as f:
        return plistlib.load(f)


def texts(value):
    """Every string in a plist's values, not its keys."""
    if isinstance(value, str):
        yield value
    elif isinstance(value, dict):
        for v in value.values():
            yield from texts(v)
    elif isinstance(value, list):
        for v in value:
            yield from texts(v)


def tables(bundle, name):
    """`name`'s texts in `bundle` by language: Xcode writes a file per language, or one for all."""
    found = {}
    for path in bundle.glob(f"*.lproj/{name}.strings"):
        found[path.parent.stem] = plist(path)
    for path in bundle.glob(f"{name}.loctable"):
        for language, table in plist(path).items():
            if isinstance(table, dict) and language != "LocProvenance":
                found[language.replace("_", "-")] = table
    return found


def check_info(name, info, problems):
    if info.get("CFBundleIdentifier") != IDENTIFIERS[name]:
        problems.append(f"{name}: its ID is {info.get('CFBundleIdentifier')!r}, not {IDENTIFIERS[name]!r}")
    if info.get("CFBundleSupportedPlatforms") != ["iPhoneOS"]:
        problems.append(f"{name}: built for {info.get('CFBundleSupportedPlatforms')}, not for iPhones")
    for mode in set(info.get("UIBackgroundModes", [])) - BACKGROUND_MODES:
        problems.append(f"{name}: the background mode {mode!r}, which no feature of this version needs")
    if info.get("NSAppTransportSecurity", {}).get("NSAllowsArbitraryLoads"):
        problems.append(f"{name}: allows unencrypted connections to anywhere (NSAllowsArbitraryLoads)")
    # The core brings its own TLS, so "no" would be untrue.
    if name.endswith(".app") and info.get("ITSAppUsesNonExemptEncryption") is not True:
        problems.append(f"{name}: ITSAppUsesNonExemptEncryption has to be true")


def check_reasons(name, bundle, info, problems):
    translated = tables(bundle, "InfoPlist")
    for key in sorted(k for k in info if k.endswith("UsageDescription")):
        missing = sorted(lang for lang in LANGUAGES if not str(translated.get(lang, {}).get(key, "")).strip())
        if missing:
            problems.append(f"{name}: {key} isn't translated: {', '.join(missing)}")


def check_texts(name, bundle, info, problems):
    places = {"Info.plist": info}
    for pattern in ("*.lproj/*.strings", "*.lproj/*.stringsdict", "*.loctable"):
        for path in bundle.glob(pattern):
            places[str(path.relative_to(bundle))] = plist(path)
    for place, content in sorted(places.items()):
        for text in texts(content):
            if hit := OTHER_SYSTEMS.search(text):
                problems.append(f"{name}: {place} names {hit[0]!r}: {text[:80]!r}")


def check_program(name, data, symbols, libraries, problems):
    for wanted, what in ((ADDRESSES, "the address"), (TEST_HOOKS, "the test option"), (PRIVATE_CALLS, "the private call")):
        for item in wanted:
            if item in data:
                problems.append(f"{name}: the program has {what} {item.decode()}")
    for library in libraries:
        if "/PrivateFrameworks/" in library:
            problems.append(f"{name}: links the private {library}")


def check_privacy(name, manifest, symbols, problems):
    if manifest is None:
        problems.append(f"{name}: no PrivacyInfo.xcprivacy")
        return
    if manifest.get("NSPrivacyTracking"):
        problems.append(f"{name}: says it tracks people")
    declared = {
        entry.get("NSPrivacyAccessedAPIType")
        for entry in manifest.get("NSPrivacyAccessedAPITypes", [])
        if entry.get("NSPrivacyAccessedAPITypeReasons")
    }
    for category, calls in REASON_NEEDED.items():
        used = sorted(calls & symbols)
        if used and category not in declared:
            problems.append(f"{name}: uses {', '.join(used)} without a reason under {category}")


def undefined_symbols(program):
    out = subprocess.run(["xcrun", "nm", "-u", "-j", str(program)], check=True, capture_output=True, text=True).stdout
    # `_stat$INODE64` and the like are the same call.
    return {re.sub(r"\$(INODE64|DARWIN_EXTSN|NOCANCEL)$", "", line.strip()) for line in out.splitlines()}


def linked_libraries(program):
    out = subprocess.run(["xcrun", "otool", "-L", str(program)], check=True, capture_output=True, text=True).stdout
    return [line.split(" (")[0].strip() for line in out.splitlines()[1:]]


def asset_names(catalog):
    out = subprocess.run(["xcrun", "assetutil", "--info", str(catalog)], check=True, capture_output=True, text=True).stdout
    return {entry.get("Name") for entry in json.loads(out)}


def check_launch_color(name, bundle, info, names_of, problems):
    color = info.get("UILaunchScreen", {}).get("UIColorName")
    catalog = bundle / "Assets.car"
    if not color:
        problems.append(f"{name}: no color to open on (UILaunchScreen, UIColorName)")
    elif not catalog.is_file() or color not in names_of(catalog):
        problems.append(f"{name}: the color it opens on, {color!r}, isn't in it")


def check(app, symbols_of=undefined_symbols, libraries_of=linked_libraries, names_of=asset_names):
    """What's wrong with the app at `app`, one line each."""
    problems = []
    bundles = [app, *sorted(app.glob("PlugIns/*.appex"))]
    names = {b.name for b in bundles}
    for name in sorted(set(IDENTIFIERS) - names):
        problems.append(f"{name} isn't in the app")
    versions = {}
    for bundle in bundles:
        name = bundle.name
        if name not in IDENTIFIERS:
            problems.append(f"{name}: a part this check doesn't know")
            continue
        if not (bundle / "Info.plist").is_file():
            problems.append(f"{name}: no Info.plist")
            continue
        info = plist(bundle / "Info.plist")
        versions[name] = (info.get("CFBundleShortVersionString"), info.get("CFBundleVersion"))
        check_info(name, info, problems)
        check_reasons(name, bundle, info, problems)
        check_texts(name, bundle, info, problems)
        if bundle == app:
            check_launch_color(name, bundle, info, names_of, problems)
        program = bundle / info.get("CFBundleExecutable", bundle.stem)
        if not program.is_file():
            problems.append(f"{name}: no program")
            continue
        symbols = symbols_of(program)
        check_program(name, program.read_bytes(), symbols, libraries_of(program), problems)
        manifest = bundle / "PrivacyInfo.xcprivacy"
        check_privacy(name, plist(manifest) if manifest.is_file() else None, symbols, problems)
    if len(set(versions.values())) > 1:
        problems.append(f"the parts have different versions: {versions}")
    if not (app / "ThirdPartyNotices.txt").is_file():
        problems.append("the app has no third-party notices")
    return problems


def main():
    parser = argparse.ArgumentParser(description="Checks the iPhone app for what the App Store refuses.")
    parser.add_argument("app", type=Path, help="the release build, NectarLink.app")
    app = parser.parse_args().app.resolve()
    if not app.is_dir():
        sys.exit(f"no app at {app}")
    problems = check(app)
    for problem in problems:
        print(problem, file=sys.stderr)
    if problems:
        sys.exit(f"{len(problems)} problem(s) the App Store would refuse")
    print("Nothing the App Store is known to refuse.")


if __name__ == "__main__":
    main()
