# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""Check a GitHub APK's libraries and ELF alignment without applying store policies.

    check_apk_alignment.py <app.apk> <llvm-readelf> [<abi>...]

With ABIs named, the APK must have libraries for exactly those."""

import runpy
import sys
import zipfile
from pathlib import Path

# Reuse the store checker's readelf parser, not its manifest or code checks.
elf = runpy.run_path(str(Path(__file__).resolve().parents[2] / "android/scripts/check-store-build.py"))


def check(apk, readelf, *abis):
    with zipfile.ZipFile(apk) as archive:
        names = archive.namelist()
        found = {name.split("/")[1] for name in names if name.startswith("lib/") and name.count("/") == 2}
        if abis and found != set(abis):
            raise SystemExit(f"Expected libraries for {', '.join(abis)}, found {', '.join(sorted(found)) or 'none'}")
        for abi in abis or ("arm64-v8a",):
            if f"lib/{abi}/libnectarlink_ffi.so" not in names:
                raise SystemExit(f"Missing {abi} libnectarlink_ffi.so")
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
