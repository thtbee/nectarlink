# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""Which CI jobs a change needs.

Reads changed paths, one per line, and prints `name=value` lines for
$GITHUB_OUTPUT. Modes:

  --pull-request  build what the changed paths touch (a pull request)
  --push          build everything, unless only docs changed (main)
  --all           build everything (a manual run, or a base we can't read)

A pull request builds each part of the project its paths reach: the core
crates, the desktop app, the Android app, the iPhone app (ios.yml), the Linux
packages, the report service or the PowerToys example. Root build settings (Cargo.toml, Cargo.lock,
the toolchain), this workflow and paths this file doesn't know build
everything, as on main. The
jobs main doesn't require and that mostly catch platform-specific breakage
(the macOS and Linux release builds, Linux on ARM64, Core on macOS and ARM64)
run on a pull request only when it touches their platform's code.

Docs are what docs-only.sh calls docs; test_ci_surfaces.py checks the two
agree.
"""

import json
import re
import sys
from pathlib import Path

# Paths that change how everything builds: a pull request touching one builds
# everything, as main does.
EVERYTHING = re.compile(
    r"^(Cargo\.(toml|lock)|rust-toolchain\.toml|\.cargo/|third_party/"
    r"|\.github/workflows/ci\.yml|\.github/actions/"
    r"|\.github/scripts/(ci_surfaces\.py|docs-only\.sh))"
)

# Paths no build or test reads beyond what every run checks anyway (format,
# log lines, generated files, licenses): the build jobs skip them.
CHECKS_ONLY = re.compile(
    r"^(docs/design/|\.github/"
    r"|(\.editorconfig|\.gitattributes|\.gitignore|LICENSE|deny\.toml"
    r"|rustfmt\.toml|flake\.(nix|lock))$)"
)

# Core crates, by who builds them. The desktop app links protocol, core, adb,
# actions and feed-signature, and its installers ship mcp; the Android app
# links ffi, which links core and feed-signature. Files outside a part's
# directories that it reads go with it:
# the core embeds the design tokens and the changelog (its tests check both),
# the Linux app embeds its tray icon from the Linux packaging, and the Windows
# installers run `cargo xtask notices`. The desktop app's Qt-free logic
# (desktop/logic, and the iPhone's Bluetooth in desktop/iphone-*) is tested with
# the core crates; its Home layout tests and the Android app's read the shared
# Home layout cases.
CORE = re.compile(
    r"^(core/|tools/xtask/|desktop/logic/|desktop/iphone-|tools/iphone-test/"
    r"|docs/design/(tokens|home-layout-cases)\.json$|CHANGELOG\.md$|docs/CHANGELOG\.zh-CN\.md$"
    # The capability list, its Kotlin output and the pins its check reads.
    r"|docs/protocol/capabilities\.json$|desktop/app/src/core_host\.rs$"
    r"|android/app/src/main/kotlin/app/nectarlink/android/core/CapabilityIds\.kt$"
    r"|android/app/src/test/kotlin/app/nectarlink/android/core/CapabilityListPinTest\.kt$)"
)
DESKTOP = re.compile(
    r"^(desktop/(?!packaging/|plasma/)|scripts/(?!build-ios-core\.sh$)|assets/|tools/xtask/"
    r"|desktop/packaging/linux/nectarlink-symbolic\.svg$"
    r"|core/nectarlink-(protocol|core|adb|actions|mcp|feed-signature)/)"
)
# The store texts (fastlane/) go with the Android app, whose store builds CI
# checks. So does the F-Droid recipe (android/fdroid/).
ANDROID = re.compile(
    r"^(android/|assets/|fastlane/|docs/design/home-layout-cases\.json$"
    # What lists the core's part of the Licenses page.
    r"|tools/xtask/src/notices(\.rs$|/)"
    # What keeps the build machine's paths out of the core.
    r"|scripts/(check-)?build-paths\.py$"
    r"|core/nectarlink-(protocol|core|adb|ffi|feed-signature)/)"
)
# What Google Play's build has of its own: its sources, the manifest it changes,
# and how it's built and checked. Its lint and the spare bundle are built only
# for these on a pull request.
PLAY = re.compile(
    r"^android/(app/src/(play|storeUpdates)/|app/src/main/AndroidManifest\.xml$|scripts/|gradle/"
    r"|(app/)?[^/]+\.(kts|properties|pro)$)"
)
# The iPhone app, built by ios.yml rather than ci.yml. It links ffi and what ffi
# links; its tests pair with the command-line client. The core embeds the
# changelog for What's new.
IOS = re.compile(
    r"^(ios/|scripts/build-ios-core\.sh$|scripts/(check-)?build-paths\.py$|tools/xtask/src/notices\.rs$|\.github/workflows/ios\.yml$|CHANGELOG\.md$|docs/CHANGELOG\.zh-CN\.md$"
    r"|core/nectarlink-(protocol|core|adb|ffi|feed-signature|cli)/)"
)
# build-translations.sh reads the offered languages from i18n.rs. The packages carry the
# widget for KDE Plasma as it is; nothing compiles it.
LINUX_PACKAGES = re.compile(
    r"^(desktop/packaging/linux/|desktop/plasma/|desktop/app/i18n/|desktop/app/src/i18n\.rs$|assets/)"
)
REPORT_SERVICE = re.compile(r"^tools/report-worker/")
# The guide's PowerToys example is its own crate, outside the workspace.
POWERTOYS = re.compile(r"^docs/guide/examples/powertoys/")
# The guide's lock screen example, which the QML tests run.
QML_EXAMPLES = re.compile(r"^docs/guide/examples/[^/]+\.qml$")

# The platform code behind the jobs that only run on a pull request touching it.
# The DMG's icon comes from assets/brand. The notices read the bundled Qt's
# bill of materials, which differs by OS.
MACOS_DESKTOP = re.compile(
    r"^(desktop/(packaging/macos/|vcam/macos/|app/src/mac/|app/cpp/mac_|.*\.mm$)|assets/brand/"
    # Files outside mac/ that macOS builds: the shared Unix event loop and tray,
    # the MP4 writer mac/ includes by path, and the macOS sound capture.
    r"|desktop/app/cpp/(unix_event_loop|linux_layer_shell)\.cpp$"
    r"|desktop/app/src/linux/mp4(\.rs$|/)|desktop/app/src/pc_audio_stream/imp/mac\.rs$"
    r"|desktop/app/src/storage/imp/unix\.rs$"
    r"|tools/xtask/src/(notices|qt_sbom)\.rs$)"
)
LINUX_DESKTOP = re.compile(
    r"^desktop/(app/src/linux/|app/cpp/linux_|app/cpp/unix_event_loop\.cpp$|app/tests/linux_|pam-unlock/"
    r"|app/src/(pc_mirror|pc_audio_stream)/imp/linux\.rs$|app/src/storage/imp/unix\.rs$"
    r"|packaging/linux/nectarlink-symbolic\.svg$)"
)
# What the Linux release builds (x64 and arm64) package the real app with: the
# copy of Qt, LayerShellQt, their notices and the checks that every library finds
# what it links and the portable download opens with what install.sh installs.
# Not Linux code, so no ARM64 debug build and tests.
LINUX_BUNDLE = re.compile(
    r"^(desktop/packaging/linux/(qt-bundle|build-layer-shell-qt|write-notices|check-libraries"
    r"|check-portable|install|build-deb|build-tarball)\.sh$"
    r"|tools/xtask/src/(notices|qt_sbom)\.rs$)"
)
ARM64_CLI = re.compile(r"^(core/nectarlink-cli/|desktop/packaging/linux/build-cli-tarball\.sh$)")
# Core files with code for one platform, found by what they say rather than by
# name: a cfg for Apple systems, or for 64-bit ARM.
APPLE_CFG = re.compile(
    r'target_os\s*=\s*"(macos|ios)"|target_vendor\s*=\s*"apple"'
    r'|not\(any\(windows,\s*target_os\s*=\s*"linux"\)\)'
)
ARM64_CFG = re.compile(r'target_arch\s*=\s*"aarch64"')

CORE_OS = ["ubuntu-latest", "ubuntu-24.04-arm", "windows-latest", "macos-latest"]
LINUX_ARCH = ["x64", "arm64"]
# The matrix checks main's ruleset requires. A matrix job that doesn't run
# reports nothing under these names and would hold a pull request forever, so
# the workflow reports each one that doesn't run as passed. A job that isn't
# required simply doesn't appear.
REQUIRED_CORE_OS = ["ubuntu-latest", "windows-latest"]
REQUIRED_LINUX_ARCH = ["x64"]

FLAGS = [
    "code",
    "core",
    "desktop",
    "android",
    "ios",
    "play",
    "linux_pkg",
    "worker",
    "powertoys",
    "macos_release",
    "linux_release",
    "fast_profile",
]


def is_docs(path):
    """docs-only.sh's rule for a single path."""
    if path.startswith("docs/design/"):
        return False
    return path.startswith(("docs/", "LICENSES/", ".github/ISSUE_TEMPLATE/")) or path.endswith(".md")


def mentions(root, path, pattern):
    """Whether the file at `path` (if it still exists) matches `pattern`."""
    try:
        return pattern.search((root / path).read_text(encoding="utf-8", errors="replace")) is not None
    except OSError:
        return False


def everything(fast_profile):
    out = {flag: True for flag in FLAGS}
    out["fast_profile"] = fast_profile
    out["core_os"] = list(CORE_OS)
    out["linux_arch"] = list(LINUX_ARCH)
    return out


def nothing():
    out = {flag: False for flag in FLAGS}
    out["core_os"] = []
    out["linux_arch"] = []
    return out


def classify(paths, mode, root=Path(".")):
    """The outputs for `paths` in `mode` ("pull-request", "push" or "all")."""
    paths = [p for p in paths if p]
    if mode == "all":
        return everything(fast_profile=False)
    # The changelog is docs for publishing, but compiled into both apps, and the
    # PowerToys and lock screen examples are code among the docs.
    def built(p):
        return not is_docs(p) or CORE.match(p) or POWERTOYS.match(p) or QML_EXAMPLES.match(p)

    if paths and not any(built(p) for p in paths):
        return nothing()
    if mode == "push":
        return everything(fast_profile=False)

    # CHANGELOG.md is docs to docs-only.sh, but in a change that builds
    # anything the core's tests read it.
    code = [p for p in paths if built(p)]
    if not code:
        # Nothing changed at all (an empty diff): build everything rather than
        # guess.
        return everything(fast_profile=True)
    for p in code:
        known = any(
            r.match(p)
            for r in (CHECKS_ONLY, CORE, DESKTOP, ANDROID, IOS, LINUX_PACKAGES, REPORT_SERVICE, POWERTOYS, QML_EXAMPLES,
                      MACOS_DESKTOP)
        )
        if EVERYTHING.match(p) or not known:
            return everything(fast_profile=True)

    def touched(pattern):
        return any(pattern.match(p) for p in code)

    core_files = [p for p in code if p.startswith("core/")]
    core_macos = any(mentions(root, p, APPLE_CFG) for p in core_files)
    core_arm64 = touched(ARM64_CLI) or any(mentions(root, p, ARM64_CFG) for p in core_files)
    linux_desktop = touched(LINUX_DESKTOP)
    changelog = "CHANGELOG.md" in code or "docs/CHANGELOG.zh-CN.md" in code

    out = {
        "code": True,
        "core": touched(CORE),
        "desktop": touched(DESKTOP) or touched(QML_EXAMPLES) or changelog,
        "android": touched(ANDROID) or changelog,
        "play": touched(PLAY),
        "ios": touched(IOS),
        "linux_pkg": touched(LINUX_PACKAGES),
        "worker": touched(REPORT_SERVICE),
        "powertoys": touched(POWERTOYS),
        "macos_release": touched(MACOS_DESKTOP),
        "linux_release": linux_desktop or touched(LINUX_BUNDLE),
        "fast_profile": True,
    }
    # Core (ubuntu-latest) always runs: it checks formatting, log lines and
    # generated files for the whole repository, and runs the core lints and
    # tests only when the core changed.
    core_os = {"ubuntu-latest"}
    if out["core"]:
        core_os.add("windows-latest")
    if core_macos:
        core_os.add("macos-latest")
    if core_arm64:
        core_os.add("ubuntu-24.04-arm")
    out["core_os"] = [os for os in CORE_OS if os in core_os]
    linux_arch = set()
    if out["desktop"]:
        linux_arch.add("x64")
    if linux_desktop:
        linux_arch.add("arm64")
    out["linux_arch"] = [arch for arch in LINUX_ARCH if arch in linux_arch]
    return out


def outputs(result):
    """`name=value` lines, with the stand-ins for required checks that don't run."""
    core_stub = [os for os in REQUIRED_CORE_OS if os not in result["core_os"]]
    linux_stub = [arch for arch in REQUIRED_LINUX_ARCH if arch not in result["linux_arch"]]
    lines = [f"{flag}={str(result[flag]).lower()}" for flag in FLAGS]
    for name, value in (
        ("core_os", result["core_os"]),
        ("core_stub_os", core_stub),
        ("linux_arch", result["linux_arch"]),
        ("linux_stub_arch", linux_stub),
    ):
        lines.append(f"{name}={json.dumps(value, separators=(',', ':'))}")
    return lines


def main(argv):
    modes = {"--pull-request": "pull-request", "--push": "push", "--all": "all"}
    if len(argv) != 2 or argv[1] not in modes:
        print(f"usage: {argv[0]} --pull-request|--push|--all < paths", file=sys.stderr)
        return 2
    paths = [] if argv[1] == "--all" else sys.stdin.read().splitlines()
    for line in outputs(classify(paths, modes[argv[1]])):
        print(line)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
