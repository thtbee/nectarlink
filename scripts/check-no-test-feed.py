#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""Checks that an updater isn't the one built for tests (the `test-feed`
feature of desktop/update), which takes its feed and the key to check it by
from a folder.

    check-no-test-feed.py [--expect-present] <nectarlink-updater.exe>...
"""

import sys

MARK = b"nectarlink-test-feed"

args = sys.argv[1:]
expected = args[:1] == ["--expect-present"]
files = args[1:] if expected else args
if not files:
    sys.exit(__doc__)
wrong = []
for path in files:
    with open(path, "rb") as f:
        if (MARK in f.read()) != expected:
            wrong.append(path)
if wrong:
    sys.exit(f"{'no test feed' if expected else 'the test feed'} in {', '.join(wrong)}")
print(f"ok: {'the' if expected else 'no'} test feed in {len(files)} file(s)")
