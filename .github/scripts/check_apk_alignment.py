# SPDX-License-Identifier: GPL-3.0-or-later
"""Check GitHub APK library and ELF alignment without applying store policies."""

import runpy
import sys
import zipfile
from pathlib import Path

# Reuse the store checker's readelf parser, not its manifest or code checks.
elf = runpy.run_path(str(Path(__file__).resolve().parents[2] / "android/scripts/check-store-build.py"))


def check(apk, readelf):
    with zipfile.ZipFile(apk) as archive:
        if "lib/arm64-v8a/libnectarlink_ffi.so" not in archive.namelist():
            raise SystemExit("Missing ARM64 libnectarlink_ffi.so")
        for entry in archive.infolist():
            parts = entry.filename.split("/")
            if len(parts) != 3 or parts[0] != "lib" or parts[1] not in elf["ABIS_64"] or not parts[2].endswith(".so"):
                continue
            alignments = elf["load_alignments"](readelf, archive.read(entry))
            if not alignments or min(alignments) < elf["PAGE_16K"]:
                raise SystemExit(f"{entry.filename}: expected 16 KB LOAD alignment, found {alignments}")
            if entry.compress_type == zipfile.ZIP_STORED and elf["data_offset"](archive.fp, entry) % elf["PAGE_16K"]:
                raise SystemExit(f"{entry.filename}: expected 16 KB ZIP alignment")


if __name__ == "__main__":
    check(*sys.argv[1:])
