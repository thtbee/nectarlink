#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
# Reads changed paths, one per line, and succeeds when none of them changes what a nightly or
# a canary brings: docs (docs-only.sh), the iPhone app, which has builds of its own (ios.yml),
# the program that tests an iPhone's Bluetooth and the report service, which runs on a server.
# CI doesn't go by this: it tests all of them.
set -euo pipefail

paths=$(grep -v -E '^(ios/|tools/(iphone-test|report-worker)/|scripts/build-ios-core\.sh$)' || true)
[ -z "$paths" ] || printf '%s\n' "$paths" | bash "$(dirname "$0")/docs-only.sh"
