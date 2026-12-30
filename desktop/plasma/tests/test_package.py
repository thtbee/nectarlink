# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""python3 -m unittest discover -s desktop/plasma/tests"""

import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest import mock
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import pack  # noqa: E402

SCRIPT = pack.PACKAGE / "contents/code/agent.sh"
PRINTS_ITS_WORDS = f"#!{sys.executable}\nimport json, sys\nprint(json.dumps(sys.argv[1:]))\n"


class PackageTest(unittest.TestCase):
    def test_it_is_well_formed(self):
        self.assertEqual(pack.problems(), [])

    def test_the_same_files_give_the_same_plasmoid(self):
        with tempfile.TemporaryDirectory() as a, tempfile.TemporaryDirectory() as b:
            one, two = pack.pack(Path(a)), pack.pack(Path(b))
            self.assertEqual(one.read_bytes(), two.read_bytes())
            self.assertIn("metadata.json", zipfile.ZipFile(one).namelist())

    def test_windows_line_endings_are_caught(self):
        with tempfile.TemporaryDirectory() as tmp:
            copy = Path(tmp) / "package"
            shutil.copytree(pack.PACKAGE, copy)
            script = copy / "contents/code/agent.sh"
            script.write_bytes(script.read_bytes().replace(b"\n", b"\r\n"))
            with mock.patch.object(pack, "PACKAGE", copy):
                self.assertIn("contents/code/agent.sh: Windows line ends", pack.problems())


@unittest.skipIf(os.name == "nt", "for Linux")
class AgentScriptTest(unittest.TestCase):
    def setUp(self):
        self.folder = tempfile.TemporaryDirectory()
        self.home = Path(self.folder.name) / "it's $(home)"
        self.home.mkdir()

    def tearDown(self):
        self.folder.cleanup()

    def install(self, place, text=PRINTS_ITS_WORDS):
        file = self.home / place
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(text)
        file.chmod(0o755)

    def run_script(self, *words):
        env = {"HOME": str(self.home), "PATH": f"{self.home}/bin:/usr/bin:/bin", "XDG_DATA_DIRS": "/nowhere"}
        return subprocess.run(["sh", str(SCRIPT), "1-x", *words], env=env, capture_output=True, text=True)

    def test_every_word_arrives_as_it_was(self):
        words = ["widget", "send", "--", "a \"b\" 'c'\n$(touch pwned) `id` 100%.txt", "-x", ""]
        self.install("bin/nectarlink-agent")
        self.assertEqual(json.loads(self.run_script(*words).stdout), words)

    def test_without_an_agent_it_says_closed_or_not_installed(self):
        if any(Path(p).exists() for p in ("/usr/lib/nectarlink/nectarlink-agent", "/opt/nectarlink/nectarlink-agent")):
            self.skipTest("NectarLink is installed here")
        gone = self.run_script("widget")
        self.assertEqual((json.loads(gone.stdout)["error"], gone.returncode), ("not_installed", 127))
        self.install(".local/share/applications/nectarlink.desktop", "[Desktop Entry]\n")
        closed = self.run_script("widget")
        self.assertEqual((json.loads(closed.stdout)["error"], closed.returncode), ("app_closed", 3))
        self.install(".local/share/nectarlink-app/nectarlink-agent")
        self.assertEqual(json.loads(self.run_script("widget").stdout), ["widget"], "from the tarball")


if __name__ == "__main__":
    unittest.main()
