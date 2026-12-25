# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import re
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import Mock

from install_qt import Unchecked, check_settings, require_checksums

LIST = "https://download.qt.io/online/Updates.xml"


class Refused(Exception):
    pass


class Checksums(unittest.TestCase):
    def setUp(self):
        self.requests = SimpleNamespace(
            get=Mock(return_value=SimpleNamespace(status_code=200, text="abc  Updates.xml")),
            exceptions=SimpleNamespace(RequestException=OSError),
        )
        self.get_text, self.get_file = Mock(return_value="<xml/>"), Mock()
        self.helper = SimpleNamespace(
            requests=self.requests, getUrl=self.get_text, downloadBinaryFile=self.get_file,
            ArchiveDownloadError=Refused, ArchiveConnectionError=Refused,
        )
        self.archives, self.metadata, self.installer = SimpleNamespace(), SimpleNamespace(), SimpleNamespace()
        require_checksums(self.helper, self.archives, self.metadata, self.installer)

    def test_a_checksum_comes_from_qt_itself(self):
        self.assertEqual(self.helper.getUrl(LIST + ".sha256", (1, 1)), "abc  Updates.xml")
        self.assertIs(self.requests.get.call_args.kwargs["allow_redirects"], False)
        for url in ("https://mirror.example/a.sha256", "https://download.qt.io.example/a.sha256",
                    "http://download.qt.io/a.sha256"):
            with self.assertRaises(Unchecked):
                self.helper.getUrl(url, (1, 1))

    def test_a_redirect_or_an_error_is_no_checksum(self):
        for status in (302, 404):
            self.requests.get.return_value.status_code = status
            with self.assertRaises(Refused):
                self.helper.getUrl(LIST + ".sha256", (1, 1))
        self.requests.get.side_effect = OSError
        with self.assertRaises(Refused):
            self.helper.getUrl(LIST + ".sha256", (1, 1))

    def test_nothing_is_fetched_without_a_checksum(self):
        for get in (self.archives.getUrl, self.metadata.getUrl):
            with self.assertRaises(Unchecked):
                get(LIST, (1, 1), None)
            self.assertEqual(get(url=LIST, timeout=(1, 1), expected_hash=b"x"), "<xml/>")
        for algorithm, expected in (("sha256", None), ("md5", b"x")):
            with self.assertRaises(Unchecked):
                self.installer.downloadBinaryFile("u", "out", algorithm, expected, (1, 1))
        self.get_file.assert_not_called()
        self.installer.downloadBinaryFile("u", "out", "sha256", b"x", (1, 1))
        self.get_file.assert_called_once()

    def test_settings_that_skip_the_checks_stop_it(self):
        check_settings(SimpleNamespace(ignore_hash=False, hash_algorithm="sha256"))
        for ignore, algorithm in ((True, "sha256"), (False, "md5")):
            with self.assertRaises(Unchecked):
                check_settings(SimpleNamespace(ignore_hash=ignore, hash_algorithm=algorithm))


class Requirements(unittest.TestCase):
    def test_every_package_has_an_exact_version_and_hashes(self):
        path = Path(__file__).resolve().parents[1] / "actions/install-qt/requirements.txt"
        text = "\n".join(l for l in path.read_text(encoding="utf-8").splitlines() if not l.startswith("#"))
        packages = [p for p in re.split(r"\n(?=\S)", text) if p.strip()]
        self.assertGreater(len(packages), 15)
        for package in packages:
            self.assertRegex(package, r"^[a-z0-9-]+==[\w.]+ \\\n")
            self.assertRegex(package, r"--hash=sha256:[0-9a-f]{64}")


if __name__ == "__main__":
    unittest.main()
