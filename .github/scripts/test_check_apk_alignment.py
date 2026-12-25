# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import io
import unittest
import zipfile
from unittest.mock import Mock, patch

from check_apk_alignment import check


class ApkAlignmentTests(unittest.TestCase):
    def apk(self, *libraries, compression=zipfile.ZIP_DEFLATED):
        data = io.BytesIO()
        with zipfile.ZipFile(data, "w", compression=compression) as archive:
            for library in libraries:
                archive.writestr("lib/" + library, b"fixture")
        return data

    def test_requires_arm64_ffi(self):
        with self.assertRaisesRegex(SystemExit, "Missing arm64-v8a"):
            check(self.apk("armeabi-v7a/libnectarlink_ffi.so"), "readelf")

    def test_an_apk_for_one_processor_has_only_its_libraries(self):
        one = self.apk("armeabi-v7a/libnectarlink_ffi.so")
        check(one, "readelf", "armeabi-v7a")
        both = self.apk("armeabi-v7a/libnectarlink_ffi.so", "arm64-v8a/libnectarlink_ffi.so")
        with self.assertRaisesRegex(SystemExit, "Expected libraries for armeabi-v7a, found arm64-v8a, armeabi-v7a"):
            check(both, "readelf", "armeabi-v7a")
        with self.assertRaisesRegex(SystemExit, "Missing armeabi-v7a"):
            check(self.apk("armeabi-v7a/libother.so"), "readelf", "armeabi-v7a")

    @patch("subprocess.run")
    def test_stored_library_needs_aligned_zip_data_even_with_aligned_segments(self, run):
        run.return_value.stdout = "LOAD ... R E 0x4000"
        with self.assertRaisesRegex(SystemExit, "16 KB ZIP alignment"):
            check(self.apk("arm64-v8a/libnectarlink_ffi.so", compression=zipfile.ZIP_STORED), "readelf")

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
