# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""Fails when something names the repository as it was called before it moved.

    python3 .github/scripts/check_addresses.py

GitHub sends the old address on only for as long as nobody takes the name, so links go to
offhive/nectarlink. OLD_ON_PURPOSE lists the files that need the old one, with the reason.
An entry that isn't needed any more fails too, so the list stays true. What only looks like
it (app IDs such as com.thtbee.nectarlink, the developer's ID, CODEOWNERS, other projects)
isn't an address of this repository, and isn't looked at.
"""

import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
# Also as it stands inside another address, and as two fields of an AppImage's update information.
OLD = re.compile(r"(?:(?<![\w.-])|(?<=%2F))thtbee(?:/|%2F|\|)nectarlink(?![\w-])", re.I)
# The same for `git grep`, which only finds the lines to look at.
ROUGHLY = r"thtbee(/|%2F|\|)nectarlink"

FEEDS = "a feed names the old address, which is all that apps up to 0.1.9-nightly.1 take"
BOTH = "knows both addresses"
OLD_ON_PURPOSE = {
    ".github/attestations/README.md": "the proofs of 0.1.7 and 0.1.8 are about the old name",
    ".github/scripts/check-published.py": "apps up to 0.1.9-nightly.1 read their feeds there",
    ".github/scripts/check-sums.sh": "the proofs of 0.1.7 and 0.1.8 are about the old name",
    ".github/scripts/check_addresses.py": "this check",
    ".github/scripts/test_check_addresses.py": "this check",
    ".github/scripts/test_check_store_build.py": BOTH,
    ".github/scripts/test_check_sums.py": "the proofs of 0.1.7 and 0.1.8 are about the old name",
    ".github/scripts/test_comment_guard.py": BOTH,
    ".github/scripts/test_write_feed.py": FEEDS,
    ".github/scripts/write-feed.py": FEEDS,
    "CHANGELOG.md": "entries up to 0.1.9 stay as they were written",
    "android/app/src/github/kotlin/app/nectarlink/android/update/AppUpdater.kt": FEEDS,
    "android/app/src/testGithub/kotlin/app/nectarlink/android/update/AppUpdaterFlowTest.kt": FEEDS,
    "android/app/src/testGithub/kotlin/app/nectarlink/android/update/AppUpdaterTest.kt": FEEDS,
    "android/scripts/check-store-build.py": BOTH,
    "desktop/app/src/updater/tests.rs": FEEDS,
    "desktop/update/src/feed.rs": FEEDS,
    "desktop/update/src/own_place.rs": FEEDS,
    "desktop/update/src/tests.rs": FEEDS,
    "desktop/update/src/win/http.rs": FEEDS,
    "docs/technical/releasing.md": "says what the old address is still for",
    "docs/technical/security-model.md": "says what the old address is still for",
    "ios/scripts/check-ios-store-build.py": BOTH,
    "ios/scripts/test_check_ios_store_build.py": BOTH,
    "scripts/test-updater.ps1": FEEDS,
    ".github/workflows/ci.yml": "only for a check before the move",
    ".github/workflows/android-emulator.yml": "only for a check before the move",
    "scripts/smoke-real-update.ps1": "only for a check before the move",
    "scripts/smoke-update-arrives.ps1": "only for a check before the move",
    "scripts/smoke-upgrade.ps1": "only for a check before the move",
}
# The changelog is newest first: from this heading down it's from before the move.
LAST_BEFORE_THE_MOVE = "## 0.1.9"


def grep(root: Path) -> list[tuple[str, int, str]]:
    """Every line in the repository's own text files that may name the old address."""
    done = subprocess.run(
        ["git", "grep", "--untracked", "-z", "-n", "-I", "-i", "-E", ROUGHLY],
        cwd=root, capture_output=True, text=True, encoding="utf-8", errors="replace",
    )  # fmt: skip
    if done.returncode > 1:
        raise SystemExit(f"git grep: {done.stderr.strip()}")
    found = []
    for line in done.stdout.split("\n"):
        if line.count("\0") >= 2:
            file, number, text = line.split("\0", 2)
            found.append((file, int(number), text))
    return found


def problems(lines: list[tuple[str, int, str]], changelog: str) -> list[str]:
    old = [(file, number, text) for file, number, text in lines if OLD.search(text)]
    headings = enumerate(changelog.splitlines(), 1)
    history = next((n for n, line in headings if line.split()[:2] == LAST_BEFORE_THE_MOVE.split()), 1)
    found = [
        f"{file}:{number}: names thtbee/nectarlink; the repository is offhive/nectarlink"
        for file, number, _ in old
        if file not in OLD_ON_PURPOSE or (file == "CHANGELOG.md" and number < history)
    ]
    needed = {file for file, _, _ in old}
    found += [
        f"{file}: names the old address no more, so take it out of OLD_ON_PURPOSE ({reason})"
        for file, reason in OLD_ON_PURPOSE.items()
        if file not in needed
    ]
    return found


def main() -> int:
    found = problems(grep(ROOT), (ROOT / "CHANGELOG.md").read_text(encoding="utf-8"))
    for problem in found:
        print(f"::error::{problem}")
    if found:
        print("A link goes to offhive/nectarlink. What needs the old address is listed in .github/scripts/check_addresses.py.")
        return 1
    print("Only what has to names the repository's old address.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
