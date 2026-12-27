# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import contextlib
import hashlib
import io
import json
import os
import tarfile
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

import cpp_cache


def counts(number):
    return {"counts": {"C/C++": number} if number else {}, "adv_counts": {}}


class CppCache(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.temp = Path(temp.name)
        self.folder, self.cache = self.temp / "sccache", self.temp / "cache"
        self.folder.mkdir()
        self.cache.mkdir()
        env = {"RUNNER_TEMP": temp.name, "CPP_CACHE_DIR": str(self.cache)}
        env |= {name: str(self.temp / name) for name in ("GITHUB_ENV", "GITHUB_OUTPUT", "GITHUB_STEP_SUMMARY")}
        patcher = patch.dict(os.environ, env)
        patcher.start()
        self.addCleanup(patcher.stop)
        os.environ.pop("NECTARLINK_CXX_CACHE", None)

    def run_main(self, step):
        with contextlib.redirect_stdout(io.StringIO()) as out:
            self.assertEqual(cpp_cache.main(["cpp_cache.py", step]), 0)
        return out.getvalue()

    def packed(self, name, program):
        path = self.temp / f"{name}.tar.gz"
        with tarfile.open(path, "w:gz") as tar:
            info = tarfile.TarInfo(f"{name}/{program}")
            info.size = 3
            tar.addfile(info, io.BytesIO(b"exe"))
        return path, hashlib.sha256(path.read_bytes()).hexdigest()

    def test_every_runner_has_an_archive(self):
        for system, machine, target in (
            ("Windows", "AMD64", "x86_64-pc-windows-msvc"),
            ("Linux", "x86_64", "x86_64-unknown-linux-musl"),
            ("Linux", "aarch64", "aarch64-unknown-linux-musl"),
            ("Darwin", "arm64", "aarch64-apple-darwin"),
        ):
            name, sha256 = cpp_cache.archive(system, machine)
            self.assertTrue(name.endswith(target))
            self.assertRegex(sha256, "^[0-9a-f]{64}$")

    def test_only_a_file_with_the_right_checksum_is_unpacked(self):
        for name, program in (("sccache-linux", "sccache"), ("sccache-windows", "sccache.exe")):
            path, sha256 = self.packed(name, program)
            with self.assertRaises(RuntimeError):
                cpp_cache.unpack(path, "0" * 64, name, self.folder)
            self.assertFalse((self.folder / program).exists())
            self.assertEqual(cpp_cache.unpack(path, sha256, name, self.folder).read_bytes(), b"exe")

    def test_a_failed_download_leaves_the_build_without_it(self):
        with patch("cpp_cache.subprocess.run", side_effect=OSError("no network")):
            self.assertIn("::warning::", self.run_main("start"))
        self.assertFalse((self.temp / "GITHUB_ENV").exists())
        # And there's nothing to save after it.
        self.run_main("finish")
        self.assertEqual((self.temp / "GITHUB_OUTPUT").read_text(), "new=false\n")

    def finish(self, hits, misses):
        stats = {"cache_hits": counts(hits), "direct_cache_hits": counts(hits), "cache_misses": counts(misses),
                 "cache_errors": counts(0), "not_cached": {}}
        os.environ["NECTARLINK_CXX_CACHE"] = "sccache"
        answer = SimpleNamespace(stdout=json.dumps({"stats": stats}))
        with patch("cpp_cache.subprocess.run", return_value=answer):
            self.run_main("finish")
        return (self.temp / "GITHUB_OUTPUT").read_text()

    def test_what_the_build_did_not_use_goes(self):
        for name, date in (("old", 1000), ("used", 3000)):
            (self.cache / name).write_bytes(b"x")
            os.utime(self.cache / name, (date, date))
        (self.folder / "started").touch()
        os.utime(self.folder / "started", (2000, 2000))
        self.assertEqual(self.finish(hits=204, misses=1), "new=true\n")
        self.assertEqual([p.name for p in self.cache.iterdir()], ["used"])
        self.assertIn("204 of 205 files reused", (self.temp / "GITHUB_STEP_SUMMARY").read_text())

    def test_a_build_that_reused_everything_saves_nothing(self):
        (self.folder / "started").touch()
        self.assertEqual(self.finish(hits=205, misses=0), "new=false\n")


if __name__ == "__main__":
    unittest.main()
