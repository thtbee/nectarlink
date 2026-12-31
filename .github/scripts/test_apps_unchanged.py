# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""python -m unittest discover -s .github/scripts -p test_apps_unchanged.py"""

import shutil
import subprocess
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("apps-unchanged.sh")


@unittest.skipUnless(shutil.which("bash"), "needs bash")
class AppsUnchanged(unittest.TestCase):
    def unchanged(self, *paths: str) -> bool:
        done = subprocess.run(["bash", SCRIPT.as_posix()], input="".join(f"{p}\n" for p in paths).encode(), capture_output=True)
        self.assertEqual(done.stderr, b"")
        return done.returncode == 0

    def test_what_makes_no_new_build(self):
        self.assertTrue(self.unchanged("ios/App/App.swift", "docs/guide/faq.md"))
        self.assertTrue(self.unchanged("tools/iphone-test/src/main.rs", "tools/report-worker/src/index.ts"))
        self.assertTrue(self.unchanged("scripts/build-ios-core.sh"))

    def test_what_does(self):
        for path in ("core/nectarlink-core/src/lib.rs", "desktop/iphone-bt/src/lib.rs", "android/ios/x.kt",
                     "docs/design/tokens.json", ".github/scripts/oldest-ok.txt"):
            with self.subTest(path=path):
                self.assertFalse(self.unchanged("ios/App/App.swift", path))


if __name__ == "__main__":
    unittest.main()
