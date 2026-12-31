#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
#
# Puts the widget for KDE Plasma (desktop/plasma) where a package keeps it.
# Only Plasma looks there: without it these are a few files nobody reads.
#
# Usage: install-plasma-widget.sh <.../share>
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
WIDGET="$(cd "${SCRIPT_DIR}/../../plasma" && pwd)"
DEST="${1:?usage: install-plasma-widget.sh <share folder>}/plasma/plasmoids/org.nectarlink.phone"

# The same files as in the .plasmoid, its translations with them.
python3 "${WIDGET}/pack.py" --unpacked "${DEST}" >/dev/null
find "${DEST}" -type d -exec chmod 0755 {} +
find "${DEST}" -type f -exec chmod 0644 {} +
