#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
#
# Puts NectarLink's icons into a hicolor tree for a package: the mark at every
# hicolor size, drawn from desktop/app/src/mark.rs (`cargo xtask hicolor`), so
# each size has its own hand-tuned geometry instead of a scaled 512 px image;
# the scalable SVG; and the one-colour symbolic icon panels recolor.
#
# Usage: install-icons.sh <.../share/icons/hicolor>
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/../../.." && pwd)"
DEST="${1:?usage: install-icons.sh <hicolor folder>}"

if command -v cargo >/dev/null 2>&1; then
    (cd "${REPO_ROOT}" && cargo xtask hicolor "${DEST}")
else
    echo "warning: cargo isn't installed, so only the 512 px icon goes in" >&2
    install -Dm 0644 "${REPO_ROOT}/assets/brand/icon-512.png" "${DEST}/512x512/apps/nectarlink.png"
fi
install -Dm 0644 "${REPO_ROOT}/assets/brand/icon.svg" "${DEST}/scalable/apps/nectarlink.svg"
install -Dm 0644 "${SCRIPT_DIR}/nectarlink-symbolic.svg" "${DEST}/symbolic/apps/nectarlink-symbolic.svg"
