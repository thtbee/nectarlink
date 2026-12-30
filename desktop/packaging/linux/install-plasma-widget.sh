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

while IFS= read -r file; do
    install -Dm 0644 "${WIDGET}/package/${file}" "${DEST}/${file}"
done < <(cd "${WIDGET}/package" && find . -type f)
# Its translations, once there are any: as pack.py puts them into the .plasmoid.
for po in "${WIDGET}"/po/*.po; do
    [[ -f "${po}" ]] || continue
    mo="${DEST}/contents/locale/$(basename "${po}" .po)/LC_MESSAGES/plasma_applet_org.nectarlink.phone.mo"
    mkdir -p "$(dirname "${mo}")"
    msgfmt --check -o "${mo}" "${po}"
done
