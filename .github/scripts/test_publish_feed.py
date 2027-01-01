# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""python -m unittest discover -s .github/scripts -p test_publish_feed.py

Runs the script against a repository in a folder, which git is told to use for GitHub's."""

import json
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent


@unittest.skipIf(os.name == "nt", "needs the runner's bash and git")
class PublishFeed(unittest.TestCase):
    def setUp(self):
        self.folder = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.folder)
        self.origin = self.folder / "origin.git"
        subprocess.run(["git", "init", "-q", "--bare", str(self.origin)], check=True)

    def publish(self, version: str, seq: int, channel: str = "stable", **env) -> subprocess.CompletedProcess:
        feed, signed = self.folder / "feed.json", self.folder / "feed.sig.json"
        feed.write_text(json.dumps({"version": version, "seq": seq}), encoding="utf-8")
        signed.write_text(json.dumps({"signed": version, "seq": seq}), encoding="utf-8")
        return subprocess.run(
            ["bash", str(HERE / "publish-feed.sh"), channel, str(feed), str(signed)],
            capture_output=True,
            text=True,
            env=os.environ
            | {
                "GH_TOKEN": "t",
                "GITHUB_REPOSITORY": "o/r",
                "GIT_CONFIG_COUNT": "1",
                "GIT_CONFIG_KEY_0": f"url.{self.origin.as_uri()}.insteadOf",
                "GIT_CONFIG_VALUE_0": "https://x-access-token:t@github.com/o/r.git",
            }
            | env,
        )

    def there(self, file: str) -> dict:
        shown = subprocess.run(["git", "-C", str(self.origin), "show", f"channels:{file}"], capture_output=True, check=True)
        return json.loads(shown.stdout)

    def test_a_feed_only_goes_forward(self):
        for seq, version in enumerate(("0.1.9", "0.1.10", "0.1.10"), 1):
            done = self.publish(version, seq)
            self.assertEqual(done.returncode, 0, done.stderr)
            self.assertEqual(self.there("stable.json"), {"version": version, "seq": seq})
            self.assertEqual(self.there("stable.sig.json"), {"signed": version, "seq": seq})

        done = self.publish("0.1.9", 4)
        self.assertNotEqual(done.returncode, 0)
        self.assertIn("0.1.10 is out already", done.stderr)
        self.assertEqual(self.there("stable.json")["seq"], 3)

    def test_nightlies_go_by_their_number(self):
        for seq, version in enumerate(("0.1.8-nightly.9", "0.1.8-nightly.10", "0.1.9-nightly.1"), 1):
            self.assertEqual(self.publish(version, seq, "nightly").returncode, 0, version)
        self.assertNotEqual(self.publish("0.1.8-nightly.11", 4, "nightly").returncode, 0)

    def test_a_release_can_be_taken_back_on_purpose(self):
        self.publish("0.1.8", 1)
        self.assertEqual(self.publish("0.1.7", 2, TAKE_BACK="true").returncode, 0)
        self.assertEqual(self.there("stable.json")["version"], "0.1.7")


if __name__ == "__main__":
    unittest.main()
