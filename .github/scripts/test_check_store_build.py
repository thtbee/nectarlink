# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""python -m unittest .github/scripts/test_check_store_build.py"""

import importlib.util
import tempfile
import unittest
import zipfile
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[2] / "android/scripts/check-store-build.py"
spec = importlib.util.spec_from_file_location("check_store_build", SCRIPT)
check_store_build = importlib.util.module_from_spec(spec)
spec.loader.exec_module(check_store_build)

GITHUB = b"https://raw.githubusercontent.com/thtbee/nectarlink/channels/"
MOVED = b"https://raw.githubusercontent.com/offhive/nectarlink/channels/"
SECOND = b"https://downloads.nectarlink.org/"
UPDATER = Path(__file__).resolve().parents[2] / "android/app/src/github/kotlin/app/nectarlink/android/update/AppUpdater.kt"


def code_problems(store: str, code: bytes) -> list[str]:
    """What the check says about the code of a bundle that has nothing else."""
    with tempfile.TemporaryDirectory() as folder:
        bundle = Path(folder) / "app.aab"
        with zipfile.ZipFile(bundle, "w") as z:
            z.writestr("base/manifest/AndroidManifest.xml", b"android.permission.INTERNET")
            z.writestr("base/dex/classes.dex", code)
        found = check_store_build.check(str(bundle), store, "readelf", None, False)
        return [problem for problem in found if problem.startswith("base/dex/")]


class StoreBuilds(unittest.TestCase):
    def test_neither_update_address_may_be_in_one(self):
        for store in ("play", "fdroid"):
            self.assertEqual(code_problems(store, b"nothing of the updater"), [])
            for address in (GITHUB, MOVED, SECOND):
                self.assertEqual(len(code_problems(store, b"\0" + address + b"\0")), 1, (store, address))

    def test_play_leads_to_no_releases_or_issues_of_either_owner(self):
        for owner in (b"thtbee", b"offhive"):
            project = b"https://github.com/" + owner + b"/nectarlink"
            self.assertEqual(code_problems("play", project + b"\0"), [], owner)
            for page in (b"/releases", b"/issues/"):
                self.assertEqual(len(code_problems("play", project + page + b"\0")), 1, (owner, page))
            self.assertEqual(len(code_problems("play", b"api.github.com/repos/" + owner + b"/nectarlink/releases\0")), 1, owner)

    def test_these_are_the_addresses_the_updater_has(self):
        source = UPDATER.read_bytes()
        for address in (GITHUB, SECOND):
            self.assertIn(address, source)


if __name__ == "__main__":
    unittest.main()
