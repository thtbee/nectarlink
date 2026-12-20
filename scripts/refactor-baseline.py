# SPDX-License-Identifier: GPL-3.0-or-later
"""Regenerates the refactor's baseline facts at the execution base (SPEC §1.2, §3.1,
§6.3, §7.3) and records them in docs/technical/refactor-results.md.

    python scripts/refactor-baseline.py [--rev SHA] [--no-write]

Everything is read from git at REV (default: where HEAD left origin/main, else
main), never from the working tree, so the result doesn't depend on what's checked
out. It prints the tables and replaces the "Execution base" section of
docs/technical/refactor-results.md (the rest of that file is kept).

What it records: line counts of every split target and exception, with the count the
spec was written against; the files of 1,500 lines or more and which list holds
each; the `two_devices.rs` test and `sleep(` counts; the `MIGRATIONS` length; the
code anchors §1.2 and §7.3 cite; the ranges of the long functions §3.1 names; the
first-parent churn of each target over the 30 days before REV; and every top-level
item of each Rust target with its lines. Line numbers are hints: briefs name symbols.
"""

import argparse
import datetime
import os
import re
import subprocess
import sys

A = "android/app/src/main/kotlin/app/nectarlink/android/"

# (path, lines at 9f4facbbb per the spec, how, step). From SPEC §3.1.
# These are the pre-split paths, read from the base commit; most are folders now.
TARGETS = [
    ("core/nectarlink-core/tests/two_devices.rs", 14690, "move (window)", "M-TWODEV"),
    ("core/nectarlink-protocol/src/messages.rs", 10984, "move (window)", "M-PROTO"),
    ("core/nectarlink-core/src/node.rs", 10820, "move (window)", "M-NODE"),
    ("core/nectarlink-core/src/store.rs", 6643, "move", "M-STORE"),
    ("core/nectarlink-core/src/transfer.rs", 4577, "move", "M-XFER"),
    ("core/nectarlink-core/src/localsend.rs", 3590, "move", "M-LOCALSEND"),
    ("core/nectarlink-core/src/features.rs", 2616, "move", "M-FEATURES"),
    ("core/nectarlink-core/src/mirror.rs", 2490, "move", "M-CMIRROR"),
    ("core/nectarlink-core/src/storage.rs", 2397, "move", "M-CSTORAGE"),
    ("core/nectarlink-core/src/usb.rs", 2388, "move", "M-USB"),
    ("core/nectarlink-core/src/session.rs", 2208, "move (keeps path)", "M-SESSION"),
    ("core/nectarlink-core/src/web_share.rs", 2120, "move (keeps path)", "M-WEBSHARE"),
    ("core/nectarlink-core/src/clipboard_history.rs", 1696, "move", "M-CLIPHIST"),
    ("core/nectarlink-core/src/deck.rs", 1673, "move", "M-CDECK"),
    ("core/nectarlink-core/src/proximity/mod.rs", 1655, "move", "M-PROX"),
    ("core/nectarlink-ffi/src/lib.rs", 7805, "move + seam + move (window)", "M-FFI1, S-FFI2, M-FFI3"),
    ("core/nectarlink-cli/src/main.rs", 6875, "move", "M-CLI"),
    ("desktop/app/src/pc_mirror.rs", 6912, "move", "M-PCMIRROR"),
    ("desktop/app/src/mirror.rs", 4834, "move", "M-DMIRROR"),
    ("desktop/app/src/storage.rs", 2860, "move", "M-DSTORAGE"),
    ("desktop/app/src/linux/storage.rs", 2502, "move", "M-LSTORAGE"),
    ("desktop/app/src/linux/input.rs", 2354, "move", "M-LINPUT"),
    ("desktop/app/src/pc_audio_stream.rs", 2138, "move", "M-PCAUDIO"),
    ("desktop/app/src/linux/tray.rs", 2097, "move", "M-LTRAY"),
    ("desktop/app/src/mac/storage.rs", 1917, "move", "M-MSTORAGE"),
    ("desktop/app/src/linux/clipboard.rs", 1721, "move", "M-LCLIP"),
    ("desktop/app/src/linux/mp4.rs", 1509, "move (keeps path)", "M-LMP4"),
    ("desktop/app/cpp/app_helpers.cpp", 3187, "move", "M-CPP"),
    ("desktop/app/src/bridge/app.rs", 6413, "move (window)", "M-BAPP"),
    ("desktop/app/src/bridge/prefs.rs", 3365, "move (window)", "M-BPREFS"),
    ("desktop/app/src/settings.rs", 5350, "move (window)", "M-SETTINGS"),
    ("desktop/app/src/folder_sync.rs", 4206, "move", "M-FSYNC"),
    ("desktop/app/src/messages.rs", 3711, "move", "M-DMESSAGES"),
    ("desktop/app/src/photos.rs", 3681, "move", "M-DPHOTOS"),
    ("desktop/app/src/phone_files.rs", 3116, "move", "M-PFILES"),
    ("desktop/app/src/updater.rs", 2816, "move", "M-UPDATER"),
    ("desktop/app/src/webcam.rs", 2463, "move", "M-WEBCAM"),
    ("desktop/app/src/state.rs", 2404, "move", "M-STATE"),
    ("desktop/app/src/home_layout.rs", 2299, "move", "S-LOGIC1, M-HLAYOUT"),
    ("desktop/app/src/command_palette.rs", 1879, "move", "M-PALETTE"),
    ("desktop/app/src/win/unlock.rs", 1866, "move (keeps path)", "M-WUNLOCK"),
    ("desktop/app/src/pointer_flow.rs", 1813, "move (window)", "S-LOGIC2, M-PFLOW"),
    ("desktop/app/src/win/tray.rs", 1775, "move", "M-WTRAY"),
    ("desktop/app/src/mirror_drag.rs", 1716, "move", "M-MDRAG"),
    ("desktop/app/src/local_api.rs", 1675, "move", "M-LOCALAPI"),
    ("desktop/app/src/recordings.rs", 1654, "move", "M-RECORD"),
    ("desktop/app/src/calls.rs", 1651, "move", "M-DCALLS"),
    ("desktop/app/src/main.rs", 1648, "move", "M-DMAIN"),
    ("desktop/app/src/win/clipboard.rs", 1575, "move (keeps path)", "M-WCLIP"),
    ("desktop/app/src/win/media_sessions.rs", 1562, "move", "M-WMEDIA"),
    ("desktop/app/src/hdc.rs", 1525, "move", "M-HDC"),
    ("desktop/app/qml/pages/SettingsPage.qml", 8189, "shell+move (window, last)", "M-QSETTINGS"),
    ("desktop/app/qml/pages/HomePage.qml", 4041, "shell+move (window)", "M-QHOME"),
    ("desktop/app/qml/pages/MessagesPage.qml", 2799, "shell+move", "M-QMSG"),
    ("desktop/app/qml/IslandWindow.qml", 2710, "shell+move", "M-QISLAND"),
    ("desktop/app/qml/ShelfWindow.qml", 2628, "shell+move", "M-QSHELF"),
    ("desktop/app/qml/pages/PhotosPage.qml", 2431, "shell+move", "M-QPHOTOS"),
    ("desktop/app/qml/MirrorWindow.qml", 2222, "shell+move", "M-QMIRROR"),
    ("desktop/app/qml/components/PhoneFilesPane.qml", 2059, "shell+move", "M-QPFILES"),
    ("desktop/app/qml/MainWindow.qml", 1827, "shell+move", "M-QMAIN"),
    ("desktop/app/qml/pages/WalkthroughPage.qml", 1786, "shell+move", "M-QWALK"),
    ("desktop/app/qml/components/NowPlaying.qml", 1645, "shell+move", "M-QNOW"),
    ("desktop/app/qml/pages/DeckPage.qml", 1537, "shell+move", "M-QDECK"),
    (A + "core/Core.kt", 5047, "deferred (§3.2)", "S-ACORE (deferred)"),
    (A + "ui/remote/PcMirrorView.kt", 3787, "move + seam", "M-APCMIRROR, S-APCVIEW"),
    (A + "ui/home/HomeScreen.kt", 3530, "move + seam", "M-AHOME, S-HOME"),
    (A + "ui/remote/RemoteScreen.kt", 2392, "move", "M-AREMOTE"),
    (A + "ui/walkthrough/WalkthroughScreen.kt", 2125, "move", "M-AWALK"),
    (A + "ui/MainActivity.kt", 1781, "move + seam", "M-AMAIN"),
    (A + "ui/desk/DeskScreen.kt", 1497, "move", "M-ADESK"),
]

# (path, lines per the spec, why). From SPEC §3.2.
EXCEPTIONS = [
    (A + "elevated/InputServer.kt", 3993, "protected"),
    (A + "elevated/Elevated.kt", 2778, "protected"),
    ("desktop/app/tests/qml/tst_islandwindow.qml", 2269, "cohesive QML test suite"),
    ("core/nectarlink-protocol/src/wire_compat.rs", 1915, "frozen wire oracle"),
    ("desktop/vcam/src/source.rs", 1874, "protected crate"),
    ("desktop/vcam/src/shm.rs", 1492, "protected crate"),
    ("desktop/vcam/src/gpu.rs", 1154, "protected crate"),
    ("desktop/app/src/linux/vcam.rs", 1036, "protected"),
    ("core/nectarlink-actions/tests/it/two_nodes.rs", 1188, "clean crate"),
    ("core/nectarlink-actions/src/handlers.rs", 1015, "clean crate"),
    ("desktop/app/build.rs", 1025, "lead-only build script"),
    (A + "storage/PhoneStorage.kt", 1304, "Kotlin class body"),
    (A + "ui/guide/FeaturesGuideData.kt", 1216, "data catalogue"),
    ("android/app/src/github/kotlin/app/nectarlink/android/update/AppUpdater.kt", 1060, "flavor class"),
    (A + "mirror/MirrorService.kt", 1048, "Kotlin class body"),
    (A + "ui/home/HomeCards.kt", 1285, "cohesive"),
    (A + "camera/ContinuityCameraActivity.kt", 1038, "cohesive"),
    (A + "core/SystemMonitors.kt", 1027, "cohesive"),
    (A + "ui/settings/SettingsKit.kt", 1008, "cohesive"),
    ("core/nectarlink-core/src/unlock.rs", 1277, "sensitive"),
    ("core/nectarlink-core/src/palette.rs", 1271, "include_str! depth"),
    ("core/nectarlink-core/src/clip_kind.rs", 1179, "cohesive"),
    ("core/nectarlink-core/src/notifications.rs", 1135, "cohesive"),
    ("core/nectarlink-core/src/pairing.rs", 1098, "cohesive"),
    ("core/nectarlink-core/src/otp.rs", 1084, "cohesive"),
    ("core/nectarlink-core/src/config.rs", 1040, "cohesive"),
    ("core/nectarlink-core/src/backup/vault.rs", 1000, "sensitive"),
    ("desktop/app/src/win/edge_drop.rs", 1478, "cohesive"),
    ("desktop/app/src/win/pointer_hooks.rs", 1443, "cohesive"),
    ("desktop/app/src/linux/media_sessions.rs", 1410, "cohesive"),
    ("desktop/app/src/deck.rs", 1290, "cohesive"),
    ("desktop/app/src/win/h264.rs", 1284, "include_bytes!"),
    ("desktop/app/src/core_host.rs", 1277, "cohesive"),
    ("desktop/app/src/win/screen_capture.rs", 1267, "cohesive"),
    ("desktop/app/src/media.rs", 1253, "cohesive"),
    ("desktop/app/src/linux/h264.rs", 1248, "cohesive"),
    ("desktop/app/src/linux/image.rs", 1240, "cohesive"),
    ("desktop/app/src/win/mp4.rs", 1241, "include_bytes!"),
    ("desktop/app/src/bridge/notifications.rs", 1225, "cohesive list model"),
    ("desktop/app/src/notifications.rs", 1223, "cohesive"),
    ("desktop/app/src/linux/toast.rs", 1184, "cohesive"),
    ("desktop/app/src/agents.rs", 1168, "cohesive"),
    ("desktop/app/src/doctor.rs", 1158, "cohesive"),
    ("desktop/app/src/bridge/mirror.rs", 1141, "cohesive"),
    ("desktop/app/src/photo_backup.rs", 1137, "cohesive"),
    ("desktop/app/src/bridge/timeline.rs", 1113, "cohesive"),
    ("desktop/app/src/linux/shell.rs", 1098, "cohesive"),
    ("desktop/app/src/win/input.rs", 1093, "cohesive"),
    ("desktop/app/src/local_api/pages.rs", 1090, "cohesive"),
    ("desktop/app/src/phone_install.rs", 1036, "cohesive"),
    ("desktop/app/src/call_audio_test.rs", 1023, "cohesive"),
    ("desktop/app/cpp/video_view.cpp", 1131, "cohesive"),
    ("desktop/app/cpp/linux_video_codec.cpp", 1109, "cohesive"),
    ("desktop/app/tests/qml/tst_settingspage.qml", 1320, "cohesive QML test"),
    ("desktop/app/qml/pages/CallsPage.qml", 1292, "cohesive"),
    ("desktop/app/qml/pages/FeaturesGuidePage.qml", 1180, "cohesive"),
    ("desktop/app/qml/pages/AppsPage.qml", 1044, "cohesive"),
    ("desktop/app/tests/qml/tst_shelfwindow.qml", 1035, "cohesive QML test"),
]

# The long functions §3.1 splits: (label, path, regex for the line that opens it, step).
LONG_FUNCTIONS = [
    ("`PcMirrorView` composable", A + "ui/remote/PcMirrorView.kt", r"^\s*(?:\w+\s+)*fun PcMirrorView\(", "S-APCVIEW"),
    ("CLI `run()`", "core/nectarlink-cli/src/main.rs", r"^\s*(?:pub\s+)?(?:async\s+)?fn run\(", "S-CLI-RUN"),
    ("`MainActivity` `App()`", A + "ui/MainActivity.kt", r"^\s*(?:\w+\s+)*fun App\(", "S-AMAIN-APP"),
    ("`Preferences::initialize()`", "desktop/app/src/bridge/prefs.rs", r"^\s*(?:pub\s+)?fn initialize\(", "S-PREFS-INIT"),
    ("`pc_mirror::capture_once()`", "desktop/app/src/pc_mirror.rs", r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn capture_once\b", "S-CAPTURE"),
    ("`command_palette::build_candidates()`", "desktop/app/src/command_palette.rs", r"^\s*(?:pub(?:\([^)]*\))?\s+)?fn build_candidates\b", "S-PAL-BUILD"),
    ("`linux::storage::handle_fuse_request()`", "desktop/app/src/linux/storage.rs", r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:unsafe\s+)?fn handle_fuse_request\b", "S-FUSE"),
]

SOURCE_EXTENSIONS = (".rs", ".kt", ".kts", ".qml", ".cpp", ".h", ".hpp", ".mm", ".py", ".ps1", ".sh", ".js", ".java")


class GitError(Exception):
    pass


def git(*args):
    result = subprocess.run(["git", *args], capture_output=True)
    if result.returncode != 0:
        raise GitError(f"git {' '.join(args)}: {result.stderr.decode('utf-8', 'replace').strip()}")
    return result.stdout.decode("utf-8", "surrogateescape")


class Repo:
    def __init__(self, rev):
        self.rev = rev
        self._cache = {}
        self.files = set(git("ls-tree", "-r", "--name-only", rev).split("\n")) - {""}

    def text(self, path):
        if path not in self._cache:
            self._cache[path] = git("show", f"{self.rev}:{path}") if path in self.files else None
        return self._cache[path]

    def lines(self, path):
        text = self.text(path)
        if text is None:
            return None
        return text.count("\n") + (0 if text.endswith("\n") or not text else 1)


# ---- lexing: code characters outside strings and comments -------------------------


def code_chars(text, lang):
    """(line, char) for every code character outside strings and comments that isn't
    whitespace, and the (first, last) lines of each comment. Strings show as one `"`.
    `lang` is "rust" or "kotlin" (a C-like fallback for anything else)."""
    out = []
    comments = []
    n = len(text)
    i = 0
    line = 1
    nested = lang in ("rust", "kotlin")
    while i < n:
        c = text[i]
        if c == "\n":
            line += 1
            i += 1
            continue
        if c in " \t\r":
            i += 1
            continue
        if text.startswith("//", i):
            j = text.find("\n", i)
            i = n if j < 0 else j
            comments.append((line, line))
            continue
        if text.startswith("/*", i):
            start, depth, j = line, 0, i
            while j < n:
                if text.startswith("/*", j) and (nested or depth == 0):
                    depth += 1
                    j += 2
                elif text.startswith("*/", j):
                    depth -= 1
                    j += 2
                    if depth == 0:
                        break
                else:
                    line += text[j] == "\n"
                    j += 1
            comments.append((start, line))
            i = j
            continue
        word_before = i > 0 and (text[i - 1].isalnum() or text[i - 1] == "_")
        if lang == "rust" and c in "bcr" and not word_before:
            raw = re.match(r'(?:br|cr|r)(#*)"', text[i:i + 260])
            if raw:
                close = '"' + raw.group(1)
                j = text.find(close, i + raw.end())
                j = n if j < 0 else j
                out.append((line, '"'))
                line += text.count("\n", i, j)
                i = j + len(close)
                continue
        if lang == "kotlin" and text.startswith('"""', i):
            j = text.find('"""', i + 3)
            j = n if j < 0 else j
            while j + 3 < n and text[j + 3] == '"':
                j += 1
            out.append((line, '"'))
            line += text.count("\n", i, j)
            i = j + 3
            continue
        quotes = '"' if lang in ("rust", "kotlin") else "\"'`"
        prefixed = lang == "rust" and c in "bc" and i + 1 < n and text[i + 1] == '"' and not word_before
        if c in quotes or prefixed:
            q = '"' if prefixed else c
            j = i + (2 if prefixed else 1)
            start = line
            while j < n and text[j] != q:
                if text[j] == "\\":
                    j += 1
                if j < n and text[j] == "\n":
                    line += 1
                j += 1
            out.append((start, '"'))
            i = j + 1
            continue
        if c == "'" and lang in ("rust", "kotlin"):
            if text.startswith("\\", i + 1):
                j = text.find("'", i + 3)
                i = (n if j < 0 else j) + 1
                out.append((line, "'"))
                continue
            if i + 2 < n and text[i + 2] == "'" and text[i + 1] != "\n":
                out.append((line, "'"))
                i += 3
                continue
            out.append((line, "'"))
            i += 1
            continue
        out.append((line, c))
        i += 1
    return out, comments


def block_end(text, start_line, lang, after_params=False):
    """The line of the `}` closing the first `{` at or after `start_line`. With
    `after_params`, the first `{` after the first parenthesised list closes (a Kotlin
    function's body, not a default lambda among its parameters)."""
    chars, _ = code_chars(text, lang)
    depth = 0
    opened = False
    parens = 0
    params_done = not after_params
    for line, c in chars:
        if line < start_line:
            continue
        if not params_done:
            if c == "(":
                parens += 1
            elif c == ")":
                parens -= 1
                params_done = parens == 0
            continue
        if c == "{":
            depth += 1
            opened = True
        elif c == "}" and opened:
            depth -= 1
            if depth == 0:
                return line
    return None


ITEM = re.compile(
    r"^(?:pub(?:\s*\([^)]*\))?\s+)?"
    r"(?:(?:default|unsafe|async|const|safe|extern(?:\s+\"[^\"]*\")?)\s+)*"
    r"(?P<kind>fn|struct|enum|union|trait|mod|type|const|static|impl|use|macro_rules!|extern\s+crate|extern)(?:(?<=!)|\b)"
    r"\s*(?P<rest>.*)$"
)
SEMI_KINDS = {"const", "static", "type", "use", "extern crate"}


def describe(line):
    text = line.strip()
    m = ITEM.match(text)
    if not m:
        macro = re.match(r"^([\w:]+)\s*!", text)
        return ("macro", macro.group(1) + "!") if macro else ("item", text[:40])
    kind = re.sub(r"\s+", " ", m.group("kind"))
    rest = m.group("rest")
    if kind == "impl":
        header = re.split(r"\{|\bwhere\b", text, maxsplit=1)[0]
        header = re.sub(r"^.*?\bimpl\b", "", header)
        return "impl", re.sub(r"\s+", " ", header.strip())
    if kind == "use":
        return "use", rest.rstrip(";").strip()
    if kind == "extern":
        return "extern", rest.split("{")[0].strip()
    name = re.match(r"^(?:mut\s+)?(?:r#)?([A-Za-z_]\w*)", rest)
    return kind, (name.group(1) if name else rest[:40])


def rust_items(text):
    """Top-level Rust items: (first line with docs and attributes, last line, kind, name)."""
    chars, comments = code_chars(text, "rust")
    lines = text.split("\n")
    comments = sorted(comments)
    found = []
    prelude = prelude_end = None
    ci = i = 0
    while i < len(chars):
        line, c = chars[i]
        while ci < len(comments) and comments[ci][0] < line:
            first, last = comments[ci]
            if prelude is None or first > prelude_end + 1:
                prelude = first
            prelude_end = max(prelude_end or 0, last)
            ci += 1
        if prelude is not None and line > prelude_end + 1:
            prelude = None
        if c == "#" and i + 1 < len(chars) and chars[i + 1][1] in "[!":
            j = i + 1
            while j < len(chars) and chars[j][1] != "[":
                j += 1
            depth = 0
            while j < len(chars):
                depth += {"[": 1, "]": -1}.get(chars[j][1], 0)
                if depth == 0 and chars[j][1] == "]":
                    break
                j += 1
            if prelude is None:
                prelude = line
            prelude_end = chars[min(j, len(chars) - 1)][0]
            i = j + 1
            continue
        kind, name = describe(lines[line - 1])
        semi_only = kind in SEMI_KINDS
        depth = 0
        j = i
        end = None
        while j < len(chars):
            ln, ch = chars[j]
            if ch in "([{":
                depth += 1
            elif ch in ")]}":
                depth -= 1
                if depth == 0 and ch == "}" and not semi_only:
                    end = ln
                    break
            elif ch == ";" and depth == 0:
                end = ln
                break
            j += 1
        end = end or chars[-1][0]
        if j + 1 < len(chars) and chars[j][1] == "}" and chars[j + 1] == (end, ";"):
            j += 1
        found.append((prelude if prelude is not None else line, end, kind, name))
        prelude = prelude_end = None
        i = j + 1
        while ci < len(comments) and comments[ci][0] <= end:
            ci += 1
    return found


# ---- facts --------------------------------------------------------------------------


def find_line(text, pattern, start=1):
    if text is None:
        return None
    rx = re.compile(pattern)
    for n, line in enumerate(text.split("\n"), start=1):
        if n >= start and rx.search(line):
            return n
    return None


def count(text, pattern, flags=0):
    return len(re.findall(pattern, text or "", flags))


def lines_matching(text, pattern):
    return sum(1 for line in (text or "").split("\n") if re.search(pattern, line))


def rust_lang(path):
    return "rust" if path.endswith(".rs") else "kotlin" if path.endswith((".kt", ".kts")) else "c"


def item_range(repo, path, pattern):
    """(start, end) of the first block whose opening line matches `pattern`."""
    text = repo.text(path)
    start = find_line(text, pattern)
    if not start:
        return None
    lang = rust_lang(path)
    return start, block_end(text, start, lang, after_params=lang == "kotlin")


def fmt_range(r):
    if not r:
        return "not found"
    return f"L{r[0]}-{r[1]}" if r[1] else f"L{r[0]}"


def migrations(repo):
    text = repo.text("core/nectarlink-core/src/store.rs")
    start = find_line(text, r"^\s*(?:pub(?:\([^)]*\))?\s+)?const MIGRATIONS\b")
    if not start:
        return None, None
    chars, _ = code_chars(text, "rust")
    depth = 0
    entries = 0
    began = False
    for line, c in chars:
        if line < start:
            continue
        if c == "=":
            began = True
            continue
        if not began:
            continue
        if c in "([{":
            depth += 1
        elif c in ")]}":
            depth -= 1
            if depth == 0:
                return entries, start
        elif c == '"' and depth == 1:
            entries += 1
    return entries, start


def qt_surface(text, type_name=None):
    """#[qproperty], #[qinvokable] and #[qsignal] counts in a cxx-qt bridge file,
    for one QObject type when `type_name` is given."""
    lines = (text or "").split("\n")
    props = invokables = signals = 0
    pending_props = 0
    for n, line in enumerate(lines):
        s = line.strip()
        if s.startswith("#[qproperty"):
            pending_props += 1
            continue
        type_decl = re.match(r"^(?:pub\s+)?type\s+(\w+)\s*=", s)
        if type_decl:
            if type_name is None or type_decl.group(1) == type_name:
                props += pending_props
            pending_props = 0
            continue
        if s.startswith("#[qinvokable]") or s.startswith("#[qsignal]"):
            # The fn's own lines, up to its `;`, name the type its self is.
            signature = ""
            for later in lines[n + 1:n + 12]:
                signature += later
                if ";" in later:
                    break
            if type_name is None or re.search(rf"self\s*:\s*(?:Pin<\s*&mut\s+{type_name}\s*>|&{type_name}\b)", signature):
                if s.startswith("#[qinvokable]"):
                    invokables += 1
                else:
                    signals += 1
        elif s and not s.startswith(("#[", "//")):
            pending_props = 0 if s.startswith(("}", "fn", "unsafe")) else pending_props
    return props, invokables, signals


def kotlin_params(text, fun):
    start = find_line(text, rf"\bfun {fun}\(")
    if not start:
        return None, None
    chars, _ = code_chars(text, "kotlin")
    depth = 0
    commas = 0
    seen_any = False
    last = None
    for line, c in chars:
        if line < start:
            continue
        if c in "([{<" and not (c == "<"):
            depth += 1
            continue
        if c in ")]}":
            depth -= 1
            if depth == 0:
                params = commas + (1 if seen_any and last != "," else 0)
                return params, start
            last = c
            continue
        if depth == 1:
            if c == ",":
                commas += 1
            else:
                seen_any = True
            last = c
    return None, start


def churn(repo, path, since):
    out = git("log", "--first-parent", f"--since={since}", "--format=%H", repo.rev, "--", path)
    return len([line for line in out.split("\n") if line])


def facts(repo):
    """(fact, value, where) rows for §1.2 and §7.3."""
    rows = []
    add = rows.append
    tool = repo.text("rust-toolchain.toml") or ""
    cargo = repo.text("Cargo.toml") or ""
    channel = re.search(r'channel\s*=\s*"([^"]+)"', tool)
    msrv = re.search(r'rust-version\s*=\s*"([^"]+)"', cargo)
    add(("Rust toolchain / workspace MSRV", f"`{channel.group(1) if channel else '?'}` / `{msrv.group(1) if msrv else '?'}`",
         f"`rust-toolchain.toml:{find_line(tool, 'channel')}`, `Cargo.toml:{find_line(cargo, 'rust-version')}`"))

    p = "core/nectarlink-core/tests/two_devices.rs"
    t = repo.text(p)
    add(("`two_devices.rs` lines / `#[tokio::test]` / `#[test]` / `sleep(`",
         f"{repo.lines(p):,} / {count(t, r'#\[tokio::test')} / {count(t, r'#\[test\]')} / {count(t, r'sleep\(')}", f"`{p}`"))

    p = "core/nectarlink-protocol/src/messages.rs"
    t = repo.text(p)
    items = rust_items(t)
    pub_mods = [it for it in items if it[2] == "mod" and it[3] != "tests"]
    tests = [it for it in items if it[2] == "mod" and it[3] == "tests"]
    add(("`messages.rs` top-level `mod` blocks (not `tests`) / `pub struct` / `pub enum` (anywhere) / `mod tests`",
         f"{len(pub_mods)} (L{pub_mods[0][0]}-{pub_mods[-1][1]}) / {count(t, r'(?m)^\s*pub struct ')} / {count(t, r'(?m)^\s*pub enum ')} / "
         + (f"L{tests[0][0]}-{tests[0][1]}" if tests else "none"), f"`{p}`") if pub_mods else ("`messages.rs`", "no modules found", f"`{p}`"))

    n, at = migrations(repo)
    add(("SQLite `MIGRATIONS` entries", f"**{n}** (`v1`-`v{n}`)", f"`core/nectarlink-core/src/store.rs:{at}`"))

    p = "core/nectarlink-core/src/node.rs"
    t = repo.text(p)
    add(("`node.rs` `impl Shared` / `impl Node` / `PeerDiagnostics` / `away_tests`",
         f"{fmt_range(item_range(repo, p, r'^impl Shared\b'))} / {fmt_range(item_range(repo, p, r'^impl Node\b'))} / "
         f"L{find_line(t, r'^pub struct PeerDiagnostics\b')} / L{find_line(t, r'^\s*mod away_tests\b')}", f"`{p}` ({repo.lines(p):,} lines)"))
    add(("QUIC keepalive / idle timeout (declared, applied); app heartbeat",
         f"L{find_line(t, r'const KEEP_ALIVE_INTERVAL')}, L{find_line(t, r'const IDLE_TIMEOUT')}; applied L{find_line(t, r'\.keep_alive_interval\(')}, "
         f"L{find_line(t, r'\.max_idle_timeout\(')}; heartbeat `session.rs:{find_line(repo.text('core/nectarlink-core/src/session.rs'), r'const HEARTBEAT_INTERVAL')}`",
         f"`{p}`, `core/nectarlink-core/src/session.rs`"))

    p = "core/nectarlink-ffi/src/lib.rs"
    t = repo.text(p)
    blocks = [(s, e) for s, e, k, name in rust_items(t) if k == "impl" and name == "NectarlinkNode"]
    add(("`ffi/lib.rs` `impl NectarlinkNode` blocks / `ReportDevice`",
         (", ".join(f"L{s}-{e}" for s, e in blocks) or "none") + f" / L{find_line(t, r'^pub struct ReportDevice\b')}",
         f"`{p}` ({repo.lines(p):,} lines)"))

    p = "desktop/app/src/settings.rs"
    t = repo.text(p)
    add(("`settings.rs` `static` items (column zero / all)",
         f"{lines_matching(t, r'^static ')} / {lines_matching(t, r'^\s*(?:pub(?:\([^)]*\))?\s+)?static ')}", f"`{p}`"))

    qml_files = sorted(f for f in repo.files if f.startswith("desktop/app/qml/") and f.endswith(".qml"))
    refs = lines = files = 0
    json_calls = json_files = 0
    for f in qml_files:
        q = repo.text(f)
        r = count(q, r"\bAppController\.")
        if r:
            refs += r
            lines += lines_matching(q, r"\bAppController\.")
            files += 1
        j = count(q, r"\bJSON\.parse\(")
        if j:
            json_calls += j
            json_files += 1
    p = "desktop/app/src/bridge/app.rs"
    props, invokables, signals = qt_surface(repo.text(p))
    add(("`AppController` surface", f"{props} `#[qproperty]`, {invokables} `#[qinvokable]`, {signals} signals; {refs} `AppController.` refs on {lines} lines in {files} QML files",
         f"`{p}`"))
    p = "desktop/app/src/bridge/prefs.rs"
    t = repo.text(p)
    pp = qt_surface(t, "Preferences")
    dp = qt_surface(t, "DeckController")
    add(("`Preferences` / `DeckController` surface (props/invokables/signals)", f"{pp[0]}/{pp[1]}/{pp[2]}; {dp[0]}/{dp[1]}/{dp[2]}", f"`{p}`"))

    models = sorted(f.rsplit("/", 1)[1][:-3] for f in repo.files if f.startswith("desktop/app/src/bridge/") and f.endswith(".rs")
                    and "QAbstractListModel" in (repo.text(f) or "") and re.search(r"#\[base\s*=\s*QAbstractListModel\]", repo.text(f) or ""))
    add(("`QAbstractListModel` bridges", f"{len(models)} ({', '.join(f'`{m}`' for m in models)})", "`desktop/app/src/bridge/*.rs`"))
    add(("`JSON.parse(` in QML", f"{json_calls} calls in {json_files} files", "`desktop/app/qml/`"))

    p = "desktop/app/qml/pages/SettingsPage.qml"
    t = repo.text(p)
    sections = [n for n, line in enumerate(t.split("\n"), 1) if re.match(r"^\s*SettingsSection\s*\{", line)]
    add(("`SettingsPage.qml` sections & refs",
         f"{len(sections)} `SettingsSection`s (L{sections[0]}-{sections[-1]}); {lines_matching(t, r'\bpage\.')} `page.` lines ({count(t, r'\bpage\.')} refs), "
         f"{lines_matching(t, r'\bsettingsLogic\b')} `settingsLogic` lines, {lines_matching(t, r'\bqsTr\(')} `qsTr(` lines ({count(t, r'\bqsTr\(')} calls)"
         if sections else "no sections found", f"`{p}`"))

    p = A + "ui/home/HomeScreen.kt"
    params, at = kotlin_params(repo.text(p), "HomeScreen")
    add(("`HomeScreen` parameter count", f"**{params}** (from L{at})", f"`android/.../ui/home/HomeScreen.kt`"))

    p = A + "core/Core.kt"
    t = repo.text(p)
    tops = [(n, line.split("(")[0].split("{")[0].strip()) for n, line in enumerate(t.split("\n"), 1)
            if re.match(r"^(?:(?:private|internal|public|data|sealed|enum|abstract|open|inline|value|annotation|suspend)\s+)*(?:class|object|interface|fun|val|var|typealias)\b", line)]
    add(("`Core.kt` top-level declarations", f"{len(tops)}: " + ", ".join(f"`{d}` (L{n})" for n, d in tops[:6]) + (" ..." if len(tops) > 6 else ""),
         f"`android/.../core/Core.kt` ({repo.lines(p):,} lines)"))

    m = repo.text("core/nectarlink-protocol/src/messages.rs")
    add(("Clipboard image caps (wire / history)",
         f"32 MiB at `messages.rs:{find_line(m, r'MAX_IMAGE_BYTES: u64 = 32 \* 1024 \* 1024', find_line(m, r'^pub mod clip\b') or 1)}`; "
         f"16 MiB at `clipboard_history.rs:{find_line(repo.text('core/nectarlink-core/src/clipboard_history.rs'), r'MAX_IMAGE_BYTES: usize = 16 \* 1024 \* 1024')}`",
         "`core/nectarlink-protocol/src/messages.rs`, `core/nectarlink-core/src/clipboard_history.rs`"))
    add(("Clipboard receive buffer", f"`clipboard.rs:{find_line(repo.text('core/nectarlink-core/src/clipboard.rs'), r'with_capacity\(size\.min\(64 \* 1024\)\)')}`",
         "`core/nectarlink-core/src/clipboard.rs`"))
    add(("`CORE_CRATES` in CI", f"line {find_line(repo.text('.github/workflows/ci.yml'), r'^\s*CORE_CRATES:')}", "`.github/workflows/ci.yml`"))
    add(("Protected Android files", f"`InputServer.kt` {repo.lines(A + 'elevated/InputServer.kt'):,}, `Elevated.kt` {repo.lines(A + 'elevated/Elevated.kt'):,}",
         "`android/.../elevated/`"))

    # §7.3 anchors.
    p = A + "ui/remote/PcMirrorView.kt"
    t = repo.text(p)
    drain = find_line(t, r"val drainJob = launch")
    add(("H3: PC-mirror output drainer (`drainJob`, `delay(12L)`)", f"L{drain}, delay at L{find_line(t, r'delay\(12L\)', drain or 1)}", "`android/.../ui/remote/PcMirrorView.kt`"))
    t = repo.text("core/nectarlink-core/src/transfer.rs")
    consts = [(n, m.group(1)) for n, line in enumerate((t or "").split("\n"), 1)
              for m in [re.match(r"^(?:pub(?:\([^)]*\))?\s+)?const ([A-Z0-9_]+)", line)] if m]
    add(("H1: transfer constants (top level)", ", ".join(f"`{name}` L{n}" for n, name in consts) or "none", "`core/nectarlink-core/src/transfer.rs`"))
    t = repo.text("core/nectarlink-protocol/src/video.rs")
    add(("H4: `read_video_packet`", f"L{find_line(t, r'fn read_video_packet\b')}", "`core/nectarlink-protocol/src/video.rs`"))
    return rows


# ---- the document ---------------------------------------------------------------------


def table(header, rows):
    out = ["| " + " | ".join(h.rstrip(" #") for h in header) + " |", "| " + " | ".join(":---" if not h.endswith("#") else "---:" for h in header) + " |"]
    out += ["| " + " | ".join(str(c) for c in row) + " |" for row in rows]
    return "\n".join(out)


def build(repo, since_days=30):
    sha = git("rev-parse", repo.rev).strip()
    subject = git("log", "-1", "--format=%s", sha).strip()
    date = git("log", "-1", "--format=%cI", sha).strip()
    when = datetime.datetime.fromisoformat(date)
    since = (when - datetime.timedelta(days=since_days)).isoformat()
    out = []
    w = out.append
    w("## Execution base")
    w("")
    w(f"Generated by `python scripts/refactor-baseline.py --rev {sha[:9]}`. Every count below is read from git at the execution base, "
      "not from a working tree. Line numbers are hints: briefs name symbols, and where a range and a symbol disagree, the symbol wins.")
    w("")
    w(f"- **Execution base:** `{sha}` ({subject})")
    w(f"- **Committed:** {when.astimezone(datetime.timezone.utc):%Y-%m-%d %H:%M} UTC")
    w(f"- **Churn window:** first-parent commits from {since[:10]} to the base ({since_days} days)")
    w("")

    w("### Codebase facts (§1.2, §7.3)")
    w("")
    w(table(["Fact", "Value at the base", "Location"], facts(repo)))
    w("")

    w("### Split targets (§3.1, §6.3)")
    w("")
    rows = []
    churns = []
    for path, spec_lines, how, step in TARGETS:
        n = repo.lines(path)
        c = churn(repo, path, since) if n is not None else 0
        churns.append((c, path))
        delta = "" if n is None else f"{n - spec_lines:+,}" if n != spec_lines else "0"
        rows.append((f"`{path.replace(A, 'android/.../')}`", f"{n:,}" if n is not None else "missing", f"{spec_lines:,}", delta, c, how, f"`{step}`"))
    w(table(["File", "Lines #", "Spec (9f4facbbb) #", "Drift #", f"Churn {since_days} d #", "How", "Step"], rows))
    w("")
    w("### Churn ranking (§5.1.1)")
    w("")
    ranked = sorted(churns, key=lambda x: (-x[0], x[1]))
    median = sorted(c for c, _ in churns)[len(churns) // 2]
    w(f"First-parent commits on `main` in the {since_days} days before the base. The median over the {len(churns)} targets is {median}.")
    w("")
    w(table(["#", "File", "Commits #"], [(i + 1, f"`{p.replace(A, 'android/.../')}`", c) for i, (c, p) in enumerate(ranked) if c > 0]))
    w("")

    w("### Exceptions (§3.2)")
    w("")
    rows = []
    for path, spec_lines, why in EXCEPTIONS:
        n = repo.lines(path)
        rows.append((f"`{path.replace(A, 'android/.../')}`", f"{n:,}" if n is not None else "missing", f"{spec_lines:,}", why))
    w(table(["File", "Lines #", "Spec #", "Why"], rows))
    w("")

    w("### Files of 1,500 lines or more")
    w("")
    listed = {p for p, *_ in TARGETS} | {p for p, *_ in EXCEPTIONS}
    big = []
    for f in sorted(repo.files):
        if f.endswith(SOURCE_EXTENSIONS) and "/i18n/" not in f and not f.startswith("third_party/"):
            n = repo.lines(f)
            if n and n >= 1500:
                kind = "target" if f in {p for p, *_ in TARGETS} else "exception" if f in listed else "**not listed**"
                big.append((f"`{f.replace(A, 'android/.../')}`", f"{n:,}", kind))
    big.sort(key=lambda r: -int(r[1].replace(",", "")))
    w(f"{len(big)} hand-written source files ({', '.join(SOURCE_EXTENSIONS)}; `third_party/` left out) have 1,500 lines or more.")
    w("")
    w(table(["File", "Lines #", "List"], big))
    w("")

    w("### Long functions (§3.1)")
    w("")
    rows = []
    for label, path, pattern, step in LONG_FUNCTIONS:
        r = item_range(repo, path, pattern)
        size = f"{r[1] - r[0] + 1:,}" if r and r[1] else "?"
        rows.append((label, f"`{path.replace(A, 'android/.../')}`", fmt_range(r), size, f"`{step}`"))
    w(table(["Function", "File", "Lines", "Length #", "Step"], rows))
    w("")

    w("### Performance baselines (§7.2)")
    w("")
    perf = [
        "Test inventories (`cargo test -- --list` per crate) and `two_devices` timing (3 runs)",
        "Core release benchmarks (`transfer_bench`, `scale_tests`, `W0-PERF` probes)",
        "`cargo tree -d --target all`, `cargo tree -i ring --target all`",
        "Build times and shipped binary sizes",
        "Windows cold start (`[PERF] cold_start_first_frame_ms`), `--minimized` tray ready, working set, idle CPU, resize, palette",
        "Android cold/warm start, PSS, gfxinfo, PC-mirror decoder wake-ups",
        "CI durations (last 5-10 green `main` runs) and failed-then-passed jobs (last 50, `H15`)",
        "`H12` phone battery, connected idle (physical phone)",
        "`H13` reconnect (physical phone, real LAN)",
        "`H14` crash and hang classes",
        "`H9b` desktop memory after visiting every page",
    ]
    w(table(["Baseline", "Result"], [(p, "pending (lead captures on hardware)") for p in perf]))
    w("")

    w("### Top-level items of each Rust target")
    w("")
    w("Every top-level item, its first line (doc comments and attributes included) and its last line.")
    w("")
    for path, *_ in TARGETS:
        if not path.endswith(".rs") or repo.text(path) is None:
            continue
        found = rust_items(repo.text(path))
        w(f"<details><summary><code>{path}</code> ({len(found)} items)</summary>")
        w("")
        w("```text")
        width = len(str(found[-1][1])) if found else 1
        for start, end, kind, name in found:
            label = f"{kind} {name}".strip()
            w(f"{start:>{width}}-{end:<{width}}  {label}")
        w("```")
        w("")
        w("</details>")
        w("")
    return "\n".join(out).rstrip() + "\n"


DOC_HEAD = """# Refactor results

Where the refactor started. Section numbers (§) refer to the refactor plan.
The execution base section is generated by `scripts/refactor-baseline.py`. Each measured
step's results, with their before and after numbers, are in section 5 of
[`docs/PERFORMANCE.md`](../PERFORMANCE.md#5-refactor-scorecard-december-2026).

"""


def write_doc(path, section):
    try:
        with open(path, encoding="utf-8") as f:
            current = f.read()
    except FileNotFoundError:
        current = DOC_HEAD
    match = re.search(r"(?ms)^## Execution base\n.*?(?=^## |\Z)", current)
    if match:
        current = current[: match.start()] + section + ("\n" if current[match.end():] else "") + current[match.end():]
    else:
        current = current.rstrip() + "\n\n" + section
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        f.write(current)


def default_rev():
    for ref in ("origin/main", "main"):
        try:
            return git("merge-base", "HEAD", ref).strip()
        except GitError:
            continue
    return "HEAD"


def main(argv=None):
    parser = argparse.ArgumentParser(description="Regenerate the refactor's baseline facts (see the top of this file).")
    parser.add_argument("--rev", help="the execution base (default: where HEAD left origin/main)")
    parser.add_argument("--days", type=int, default=30, help="the churn window in days (default 30)")
    parser.add_argument("--no-write", action="store_true", help="print only; don't touch docs/technical/refactor-results.md")
    args = parser.parse_args(argv)
    try:
        top = git("rev-parse", "--show-toplevel").strip()
        os.chdir(top)
        repo = Repo(args.rev or default_rev())
        section = build(repo, args.days)
    except GitError as e:
        print(f"refactor-baseline: {e}", file=sys.stderr)
        return 2
    sys.stdout.reconfigure(encoding="utf-8")
    print(section)
    if not args.no_write:
        write_doc(os.path.join("docs", "technical", "refactor-results.md"), section)
        print("Wrote docs/technical/refactor-results.md", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
