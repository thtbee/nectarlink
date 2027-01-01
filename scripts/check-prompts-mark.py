#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""Checks that the app has the mark the updater looks for before it starts it
for an administrator prompt (desktop/update/src/prompts.rs). Without it phones
that may answer them would never see one.

    check-prompts-mark.py <nectarlink-desktop.exe>...
"""

import re
import sys
from pathlib import Path

files = sys.argv[1:]
if not files:
    sys.exit(__doc__)
source = Path(__file__).parent.parent / "desktop/update/src/prompts.rs"
found = re.search(r'pub const MARK: &\[u8\] = b"([^"]+)"', source.read_text("utf-8"))
if not found:
    sys.exit(f"no MARK in {source}")
mark = found[1].encode()
missing = [path for path in files if mark not in Path(path).read_bytes()]
if missing:
    sys.exit(f"no mark for administrator prompts in {', '.join(missing)}")
print(f"ok: {len(files)} file(s) with the mark for administrator prompts")
