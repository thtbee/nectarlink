# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""python -m unittest discover -s .github/scripts -p test_write_feed.py"""

import contextlib
import importlib.util
import io
import json
import tempfile
import unittest
from pathlib import Path
from unittest import mock

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("write_feed", HERE / "write-feed.py")
write_feed = importlib.util.module_from_spec(spec)
spec.loader.exec_module(write_feed)


class WriteFeed(unittest.TestCase):
    def files(self, repository: str, **apk) -> list[dict]:
        return self.feed(repository, **apk)["files"]

    def feed(self, repository: str, **apk) -> dict:
        name = "Nectarlink-0.1.8-android.apk"
        base = f"https://github.com/{repository}/releases"
        release = {
            "url": f"{base}/tag/v0.1.8",
            "publishedAt": "2027-01-02T03:04:05Z",
            "isDraft": False,
            "assets": [
                {"name": name, "url": f"{base}/download/v0.1.8/{name}", "size": 5} | apk,
                {"name": "other.apk", "url": "https://example.com/other.apk", "size": 5},
            ],
        }
        with tempfile.TemporaryDirectory() as folder:
            sums, out = Path(folder) / "sums", Path(folder) / "stable.json"
            sums.write_text(f"{'a' * 64}  {name}\n", encoding="utf-8")
            argv = ["write-feed.py", "--sums", str(sums), "stable", "v0.1.8", "", str(out)]
            with (
                mock.patch.object(write_feed, "gh", lambda *_: json.dumps(release)),
                mock.patch.dict(write_feed.os.environ, {"GITHUB_REPOSITORY": repository}),
                mock.patch("sys.argv", argv),
                contextlib.redirect_stdout(io.StringIO()),
            ):
                write_feed.main()
            return json.loads(out.read_text(encoding="utf-8"))

    def test_the_addresses_stay_the_ones_the_apps_take(self):
        expected = "https://github.com/thtbee/nectarlink/releases/download/v0.1.8/Nectarlink-0.1.8-android.apk"
        for repository in ("thtbee/nectarlink", "some-organisation/nectarlink"):
            self.assertEqual([file["url"] for file in self.files(repository)], [expected], repository)

    def test_every_file_has_to_be_there_as_it_was_built(self):
        self.files("thtbee/nectarlink", state="uploaded", digest="sha256:" + "a" * 64)
        self.files("thtbee/nectarlink", digest=None)
        for wrong in ({"name": "gone.apk"}, {"state": "starter"}, {"digest": "sha256:" + "b" * 64}):
            with self.assertRaises(SystemExit, msg=wrong):
                self.files("thtbee/nectarlink", **wrong)

    def test_it_names_the_oldest_version_a_pc_may_go_back_to(self):
        oldest = (HERE / "oldest-ok.txt").read_text(encoding="utf-8").strip()
        self.assertEqual(self.feed("thtbee/nectarlink")["oldest_ok"], oldest)

    def test_the_apps_take_them(self):
        root = HERE.parents[1]
        for source in (
            "desktop/update/src/feed.rs",
            "android/app/src/github/kotlin/app/nectarlink/android/update/AppUpdater.kt",
        ):
            text = (root / source).read_text(encoding="utf-8")
            self.assertIn(f'RELEASE_DOWNLOADS{": &str" if source.endswith(".rs") else ""} = "{write_feed.APPS_DOWNLOADS}"', text)


if __name__ == "__main__":
    unittest.main()
