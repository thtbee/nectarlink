#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""Checks the Google Play and F-Droid builds of the phone app for what their
store doesn't allow, so it can't slip back in unnoticed (docs/technical/app-stores.md).

    python android/scripts/check-store-build.py play <bundle.aab | app.apk>... --readelf <llvm-readelf> [--aapt2 <aapt2>] [--without-banking-pause]
    python android/scripts/check-store-build.py fdroid <app.apk> --readelf <llvm-readelf> [--aapt2 <aapt2>]

Each file is a release build of that flavor: an App Bundle (`bundlePlayRelease`)
or an APK. For each it checks:

- the merged manifest: the permissions and components the store leaves out
  are gone, and what it needs is there (an APK's through aapt2; a bundle's
  manifest is protobuf, whose strings are stored as they are, so it is
  searched for the names);
- the code: none of the self-updater's, the donation page's or (Play) GitHub's
  addresses, and none of the classes the store build leaves out;
- the build isn't debuggable, and (Play) Assist's accessibility service doesn't
  claim to be an accessibility tool (`isAccessibilityTool`);
- every 64-bit native library: each LOAD segment aligned to 16 KB pages
  (`llvm-readelf -l`, which Play requires since November 2025), and in an APK
  stored at a 16 KB boundary; and there are 64-bit ARM (arm64-v8a) libraries,
  which Play requires;
- F-Droid: no Google dependency-info block in the APK signing block, which
  F-Droid refuses (the check is aihehye's, from #630).
"""

import argparse
import re
import struct
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path


# What each store build must not ask for.
PLAY_REMOVED_PERMISSIONS = [
    "android.permission.REQUEST_INSTALL_PACKAGES",
    "android.permission.UPDATE_PACKAGES_WITHOUT_USER_ACTION",
    "android.permission.USE_FULL_SCREEN_INTENT",
    "android.permission.SYSTEM_ALERT_WINDOW",
    "android.permission.REQUEST_IGNORE_BATTERY_OPTIMIZATIONS",
    "android.permission.MANAGE_EXTERNAL_STORAGE",
    "android.permission.QUERY_ALL_PACKAGES",
]
# What no library may bring into the Play build either: Play reviews each of these on
# its own (advertising ID, location, exact alarms, SMS beyond reading and sending,
# outgoing calls, device admin), and the Play build asks for none of them.
PLAY_HIGH_RISK_PERMISSIONS = [
    "com.google.android.gms.permission.AD_ID",
    "android.permission.ACCESS_FINE_LOCATION",
    "android.permission.ACCESS_COARSE_LOCATION",
    "android.permission.ACCESS_BACKGROUND_LOCATION",
    "android.permission.SCHEDULE_EXACT_ALARM",
    "android.permission.USE_EXACT_ALARM",
    "android.permission.RECEIVE_SMS",
    "android.permission.WRITE_SMS",
    "android.permission.PROCESS_OUTGOING_CALLS",
    "android.permission.BIND_DEVICE_ADMIN",
]
PLAY_REQUIRED_PERMISSIONS = [
    # Uninstalling from the PC through Android's own dialog.
    "android.permission.REQUEST_DELETE_PACKAGES",
]
# Components by their name under the app's package (app.nectarlink.android): the
# merged manifest may spell them in full or from the dot, and either contains this.
PLAY_REMOVED_COMPONENTS = [
    ".update.AppUpdater$InstallResult",
    ".ui.StarNotification$Receiver",
    ".service.PcStartActivity",
]
PLAY_REQUIRED_COMPONENTS = [
    ".storage.PickFolderActivity",
    ".photos.TrashRequestActivity",
    ".core.UninstallRequestActivity",
]
# The Play build made without Assist on demand and Pause for banking apps.
LEAN_REMOVED_PERMISSIONS = ["android.permission.PACKAGE_USAGE_STATS"]
LEAN_REMOVED_COMPONENTS = [
    ".banking.OpenWithPauseActivity",
    ".banking.BankingPause$ResumeReceiver",
]
# The Nectarlink Services add-on: the Play build doesn't look for it.
PLAY_REMOVED_MANIFEST_TEXT = ["sn.nectarlink.services"]

FDROID_REMOVED_PERMISSIONS = ["android.permission.UPDATE_PACKAGES_WITHOUT_USER_ACTION"]
# The GitHub build's features F-Droid keeps.
FDROID_REQUIRED_PERMISSIONS = [
    "android.permission.REQUEST_INSTALL_PACKAGES",
    "android.permission.USE_FULL_SCREEN_INTENT",
    "android.permission.MANAGE_EXTERNAL_STORAGE",
]
FDROID_REMOVED_COMPONENTS = [".update.AppUpdater$InstallResult"]

# Text in the code: the update feeds and downloads (self-update), the donation
# page, and for Play the repository's releases and issues.
# The repository moved from the first to the second, and GitHub answers for both.
PROJECTS = [b"thtbee/nectarlink", b"offhive/nectarlink"]
SELF_UPDATE_TEXT = [
    b"releases/download/",
    *(b"api.github.com/repos/" + project + b"/releases" for project in PROJECTS),
    *(b"raw.githubusercontent.com/" + project + b"/channels/" for project in PROJECTS),
    # The second place for the same feeds and downloads.
    b"downloads.nectarlink.org",
    b"nightly.json",
    b"Lapp/nectarlink/android/update/AppUpdater$InstallResult;",
]
STORE_FORBIDDEN_TEXT = SELF_UPDATE_TEXT + [b"backup.read", b"backup.contacts", b"for a backup: "]
PLAY_FORBIDDEN_TEXT = STORE_FORBIDDEN_TEXT + [
    b"buymeacoffee.com",
    *(b"github.com/" + project + b"/releases" for project in PROJECTS),
    *(b"github.com/" + project + b"/issues/" for project in PROJECTS),
    # Elevated's self-grant of Android 15's sensitive-notification access (only
    # written out in branches the Play build doesn't have).
    b"RECEIVE_SENSITIVE_NOTIFICATIONS",
    # The screen that started the camera or microphone without a tap: out of the
    # manifest, and so out of the code too.
    b"Lapp/nectarlink/android/service/PcStartActivity;",
    b"paused_other_services", b"original_services", b"Lapp/nectarlink/android/banking/BankingServiceChoices;",
    b"sn.nectarlink.services", b"Lapp/nectarlink/services/INectarlinkService;",
    # System apps (#762): the helper uses separate argv entries, not shell lines.
    b"ALLAPPS", b"pm disable-user", b"disable-user", b"pm clear", b"install-existing",
    # The helper reading the phone's input devices to light a screen dark for a PC
    # (#1424): Play Protect takes it for a keylogger.
    b"/dev/input/", b"/sys/class/input", b"getevent",
    # Writing the phone's messages as the shell (allowing the shell's SMS write app-op).
    b"WRITE_SMS",
]
FDROID_FORBIDDEN_TEXT = STORE_FORBIDDEN_TEXT + [b"play.google.com", b"market://"]

PAGE_16K = 0x4000
APK_SIG_BLOCK_MAGIC = b"APK Sig Block 42"
DEPENDENCY_INFO_BLOCK_ID = 0x504B4453
ABIS_64 = ("arm64-v8a", "x86_64")
ABI_ARM64 = "arm64-v8a"
# Assist's accessibility service config (res/xml, maybe under a shortened name), as
# a bundle's protobuf XML or an APK's binary XML stores its strings.
ACCESSIBILITY_SERVICE = "accessibility-service"
ACCESSIBILITY_TOOL = "isAccessibilityTool"
NOT_RESOURCE_XML = (".png", ".webp", ".jpg", ".jpeg", ".gif", ".ttf", ".otf", ".ogg", ".mp3", ".arsc", ".pb")


def mentions(data: bytes, text: str) -> bool:
    """Whether [data] holds [text], as UTF-8 or as UTF-16 (binary XML string pools use either)."""
    return text.encode() in data or text.encode("utf-16-le") in data


def apk_debuggable(tree: str) -> bool:
    """Whether aapt2's manifest tree sets android:debuggable to true."""
    for line in tree.splitlines():
        m = re.search(r"debuggable\(0x0101000f\)=(\S+)", line)
        if m and m.group(1) not in ("false", "(type 0x12)0x0"):
            return True
    return False


def apk_manifest(apk: str, aapt2: str) -> tuple[set[str], str]:
    """An APK's permissions, and its whole manifest as text (aapt2's tree)."""
    tree = subprocess.run(
        [aapt2, "dump", "xmltree", "--file", "AndroidManifest.xml", apk],
        check=True, capture_output=True, text=True,
    ).stdout
    permissions = set()
    element = None
    for line in tree.splitlines():
        m = re.match(r"\s*E: (\S+)", line)
        if m:
            element = m.group(1)
            continue
        m = re.match(r'\s*A: (?:http://schemas.android.com/apk/res/android:)?name\(0x01010003\)="([^"]+)"', line)
        if m and element in ("uses-permission", "uses-permission-sdk-23"):
            permissions.add(m.group(1))
    return permissions, tree


def has_dependency_info_block(raw) -> bool:
    """Whether the APK signing block carries Google's DEPENDENCY_INFO_BLOCK (aihehye, #630)."""
    raw.seek(0, 2)
    size = raw.tell()
    tail_len = min(size, 65536 + 22)
    raw.seek(size - tail_len)
    tail = raw.read(tail_len)
    eocd = tail.rfind(b"PK\x05\x06")
    if eocd < 0 or eocd + 20 > len(tail):
        return False
    cd_offset = struct.unpack_from("<I", tail, eocd + 16)[0]
    if cd_offset < 32:
        return False
    raw.seek(cd_offset - 24)
    block_size, magic = struct.unpack("<Q16s", raw.read(24))
    if magic != APK_SIG_BLOCK_MAGIC:
        return False
    start = cd_offset - block_size - 8
    if start < 0:
        return False
    pos = start + 8
    end = cd_offset - 24
    while pos + 12 <= end:
        raw.seek(pos)
        pair_len, block_id = struct.unpack("<QI", raw.read(12))
        if block_id == DEPENDENCY_INFO_BLOCK_ID:
            return True
        if pair_len < 4:
            break
        pos += 8 + pair_len
    return False


def load_alignments(readelf: str, library: bytes) -> list[int]:
    """The alignment of each LOAD segment of a native library, from `llvm-readelf -l`."""
    with tempfile.NamedTemporaryFile(suffix=".so", delete=False) as f:
        f.write(library)
        path = f.name
    try:
        out = subprocess.run([readelf, "-l", "--wide", path], check=True, capture_output=True, text=True).stdout
    finally:
        Path(path).unlink(missing_ok=True)
    # Type Offset VirtAddr PhysAddr FileSiz MemSiz Flg Align; Flg may be "R E" (two words).
    aligns = []
    for line in out.splitlines():
        words = line.split()
        if words and words[0] == "LOAD":
            aligns.append(int(words[-1], 16))
    return aligns


def data_offset(raw, info: zipfile.ZipInfo) -> int:
    """Where an entry's bytes start: after its local header, whose extra field
    (zipalign's padding) can differ from the central directory's."""
    raw.seek(info.header_offset + 26)
    name_len, extra_len = struct.unpack("<HH", raw.read(4))
    return info.header_offset + 30 + name_len + extra_len


def check(path: str, store: str, readelf: str, aapt2: str | None, lean: bool) -> list[str]:
    problems = []
    bundle = path.endswith(".aab")
    play = store == "play"
    removed_permissions = PLAY_REMOVED_PERMISSIONS + PLAY_HIGH_RISK_PERMISSIONS if play else FDROID_REMOVED_PERMISSIONS
    required_permissions = PLAY_REQUIRED_PERMISSIONS if play else FDROID_REQUIRED_PERMISSIONS
    removed_components = PLAY_REMOVED_COMPONENTS if play else FDROID_REMOVED_COMPONENTS
    required_components = PLAY_REQUIRED_COMPONENTS if play else []
    removed_text = PLAY_REMOVED_MANIFEST_TEXT if play else []
    forbidden = PLAY_FORBIDDEN_TEXT if play else FDROID_FORBIDDEN_TEXT
    if play and lean:
        # Assist still reads enabled_accessibility_services to show its status.
        forbidden = forbidden + [
            b"was_wireless_debugging", b"app.nectarlink.action.BANKING_RESUME", b"was_developer",
            b"queryEvents", b"android:get_usage_stats", b"GET_USAGE_STATS allow",
            b"Lapp/nectarlink/android/banking/OpenWithPauseActivity;", b"USAGE_ACCESS_SETTINGS",
        ]
        removed_permissions = removed_permissions + LEAN_REMOVED_PERMISSIONS
        removed_components = removed_components + LEAN_REMOVED_COMPONENTS

    with open(path, "rb") as raw, zipfile.ZipFile(path) as z:
        names = z.namelist()
        # The manifest.
        if bundle:
            manifest = z.read("base/manifest/AndroidManifest.xml")
            if b"android.permission.INTERNET" not in manifest:
                problems.append("found no permissions in the bundle's manifest: is this the right file?")
            has = lambda text: text.encode() in manifest  # noqa: E731
            # The attribute's name, then its value as written (protobuf fields 2 and 3).
            debuggable = b"debuggable\x1a\x04true" in manifest
        else:
            if not aapt2:
                return ["an APK needs --aapt2"]
            permissions, tree = apk_manifest(path, aapt2)
            if not permissions:
                problems.append("read no permissions from the manifest: is this the right file?")
            has = lambda text: text in permissions or text in tree  # noqa: E731
            debuggable = apk_debuggable(tree)
        for permission in removed_permissions:
            if has(permission):
                problems.append(f"the manifest asks for {permission}")
        for permission in required_permissions:
            if not has(permission):
                problems.append(f"the manifest doesn't ask for {permission}")
        for component in removed_components:
            if has(component):
                problems.append(f"the manifest has {component}")
        for component in required_components:
            if not has(component):
                problems.append(f"the manifest is missing {component}")
        for text in removed_text:
            if has(text):
                problems.append(f"the manifest mentions {text}")
        if debuggable:
            problems.append("the manifest makes the app debuggable (android:debuggable)")

        # Assist's accessibility service: Play takes isAccessibilityTool as a claim that
        # the app is built for people with disabilities, which NectarLink isn't.
        if play:
            resources = [
                n for n in names
                if re.match(r"(base/)?res/", n) and not n.lower().endswith(NOT_RESOURCE_XML)
            ]
            services = 0
            for name in resources:
                data = z.read(name)
                if not mentions(data, ACCESSIBILITY_SERVICE):
                    continue
                services += 1
                if mentions(data, ACCESSIBILITY_TOOL):
                    problems.append(f"{name} sets {ACCESSIBILITY_TOOL}")
            if not services:
                problems.append("found no accessibility service config to check for isAccessibilityTool")

        # The code.
        dexes = [n for n in names if re.fullmatch(r"(base/dex/)?classes\d*\.dex", n)]
        if not dexes:
            problems.append("no code (classes.dex)")
        for name in dexes:
            code = z.read(name)
            for text in forbidden:
                if text in code:
                    problems.append(f"{name} has {text.decode()!r}")

        # Native libraries: 16 KB pages.
        libs = [n for n in names if re.fullmatch(r"(base/)?lib/[^/]+/[^/]+\.so", n)]
        if not libs:
            problems.append("no native libraries")
        elif not any(n.split("/")[-2] == ABI_ARM64 for n in libs):
            problems.append(f"no {ABI_ARM64} native libraries: Play needs the 64-bit ARM ones")
        for name in libs:
            abi = name.split("/")[-2]
            if abi not in ABIS_64:
                continue
            aligns = load_alignments(readelf, z.read(name))
            if not aligns:
                problems.append(f"{name}: llvm-readelf found no LOAD segments")
            for i, align in enumerate(aligns):
                if align < PAGE_16K:
                    problems.append(f"{name}: LOAD #{i} aligned to {align:#x}, not 16 KB")
            info = z.getinfo(name)
            if not bundle and info.compress_type == zipfile.ZIP_STORED and data_offset(raw, info) % PAGE_16K:
                problems.append(f"{name} isn't at a 16 KB boundary in the APK (zipalign -P 16)")

        if store == "fdroid" and not bundle and has_dependency_info_block(raw):
            problems.append("the APK signing block has Google's DEPENDENCY_INFO_BLOCK (0x504b4453)")

    libs64 = sum(1 for n in libs if n.split("/")[-2] in ABIS_64)
    print(f"{path}: {len(dexes)} dex files, {len(libs)} native libraries ({libs64} 64-bit, checked for 16 KB pages)")
    return problems


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("store", choices=["play", "fdroid"])
    parser.add_argument("files", nargs="+")
    parser.add_argument("--readelf", required=True, help="the NDK's llvm-readelf")
    parser.add_argument("--aapt2", help="aapt2 from the build tools, for APKs")
    parser.add_argument("--without-banking-pause", action="store_true",
                        help="the Play build made with -Pnectarlink.play.bankingPause=false")
    args = parser.parse_args()
    failed = False
    for path in args.files:
        problems = check(path, args.store, args.readelf, args.aapt2, args.without_banking_pause)
        for problem in problems:
            print(f"error: {path}: {problem}")
        failed = failed or bool(problems)
    if failed:
        return 1
    print(f"The {'Google Play' if args.store == 'play' else 'F-Droid'} build is clean.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
