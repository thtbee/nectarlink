# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""python -m unittest discover -s .github/scripts -p test_release_there.py

Runs the script with a stand-in for `gh`."""

import os
import subprocess
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
GH = """#!/bin/sh
echo "$2" >> "$THERE/asked"
case "$2" in
    view) cat "$THERE/draft" 2>/dev/null ;;
    download) cat "$THERE/sums" ;;
esac
"""


@unittest.skipIf(os.name == "nt", "needs the runner's bash")
class ReleaseThere(unittest.TestCase):
    def ask(self, draft: str | None, sums: str = "") -> tuple[int, str, list[str]]:
        with tempfile.TemporaryDirectory() as folder:
            there = Path(folder)
            gh = there / "gh"
            gh.write_text(GH, encoding="utf-8")
            gh.chmod(0o755)
            if draft is not None:
                (there / "draft").write_text(draft + "\n", encoding="utf-8")
            (there / "sums").write_text(sums, encoding="utf-8")
            (there / "ours").write_text("abc  app.exe\n", encoding="utf-8")
            done = subprocess.run(
                ["bash", str(HERE / "release-there.sh"), "v0.1.8-nightly.11", str(there / "ours")],
                capture_output=True,
                text=True,
                env=os.environ | {"PATH": f"{folder}:{os.environ['PATH']}", "THERE": folder, "GITHUB_REPOSITORY": "o/r"},
            )
            return done.returncode, done.stdout.strip(), (there / "asked").read_text(encoding="utf-8").split()

    def test_a_first_run_makes_it(self):
        self.assertEqual(self.ask(None), (0, "no", ["view"]))

    def test_a_run_started_again_goes_on_after_it(self):
        self.assertEqual(self.ask("false", "abc  app.exe\n"), (0, "yes", ["view", "download"]))

    def test_a_draft_that_was_left_makes_way(self):
        self.assertEqual(self.ask("true"), (0, "no", ["view", "delete"]))

    def test_other_files_stop_it(self):
        code, said, asked = self.ask("false", "def  app.exe\n")
        self.assertNotEqual(code, 0)
        self.assertEqual((said, asked), ("", ["view", "download"]))


if __name__ == "__main__":
    unittest.main()
