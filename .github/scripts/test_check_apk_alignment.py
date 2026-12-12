# SPDX-License-Identifier: GPL-3.0-or-later
import io
import unittest
import zipfile
from unittest.mock import Mock, patch

from check_apk_alignment import check


class ApkAlignmentTests(unittest.TestCase):
    def apk(self, *libraries):
        data = io.BytesIO()
        with zipfile.ZipFile(data, "w") as archive:
            for library in libraries:
                archive.writestr("lib/" + library, b"fixture")
        return data

    def test_requires_arm64_ffi(self):
        with self.assertRaisesRegex(SystemExit, "Missing ARM64"):
            check(self.apk("armeabi-v7a/libnectarlink_ffi.so"), "readelf")

    @patch("subprocess.run")
    def test_checks_every_load_in_every_64_bit_library(self, run):
        apk = self.apk("armeabi-v7a/libother.so", "arm64-v8a/libnectarlink_ffi.so", "arm64-v8a/libother.so")
        run.return_value.stdout = "LOAD ... R E 0x4000\nLOAD ... RW 0x10000"
        check(apk, "readelf")
        self.assertEqual(run.call_count, 2)
        for bad in ("", "LOAD ... R 0x4000\nLOAD ... RW 0x1000"):
            run.side_effect = [run.return_value, Mock(stdout=bad)]
            with self.assertRaisesRegex(SystemExit, "libother.so"):
                check(apk, "readelf")
