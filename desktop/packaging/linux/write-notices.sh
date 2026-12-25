#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
# Writes the license and notices a Linux package ships into a folder:
#   LICENSE                  NectarLink's license, the GPL version 3
#   THIRD-PARTY-NOTICES.txt  what the package includes, under which terms
#                            (cargo xtask notices: the crates, Qt and the
#                            third-party code inside it, ICU, the FFmpeg
#                            adapters, fonts and icons)
#
#   write-notices.sh FOLDER [ARCH [QT_PREFIX SHIPPED]]
#
# A package that bundles Qt names the Qt install it came from and the folder
# its copy is in (lib/, plugins/, qml/): the notices then list the third-party
# code inside those libraries and plugins, from that Qt's own bill of
# materials (QT_PREFIX/sbom). Run it after the Qt is copied.
#
# NOTICES: a notices file already written, used as is (test-install.sh).

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/../../.." && pwd)"
USAGE="usage: write-notices.sh FOLDER [ARCH [QT_PREFIX SHIPPED]]"
DEST="${1:?${USAGE}}"
ARCH="${2:-$(uname -m)}"
QT_PREFIX="${3:-}"
SHIPPED="${4:-}"
if [[ $# -gt 2 && ( -z "${QT_PREFIX}" || -z "${SHIPPED}" ) ]]; then
    echo "error: ${USAGE} (a bundled Qt needs both)" >&2
    exit 1
fi

case "${ARCH}" in
    x86_64|amd64) TARGET="x86_64-unknown-linux-gnu" ;;
    aarch64|arm64) TARGET="aarch64-unknown-linux-gnu" ;;
    *) echo "error: no notices for architecture ${ARCH}" >&2; exit 1 ;;
esac

mkdir -p "${DEST}"
install -m 0644 "${REPO_ROOT}/LICENSE" "${DEST}/LICENSE"
if [[ -n "${NOTICES:-}" ]]; then
    install -m 0644 "${NOTICES}" "${DEST}/THIRD-PARTY-NOTICES.txt"
else
    qt_args=()
    if [[ -n "${QT_PREFIX}" ]]; then
        qt_args=(--qt "${QT_PREFIX}" --shipped "${SHIPPED}")
    fi
    (cd "${REPO_ROOT}" && cargo xtask notices "${DEST}/THIRD-PARTY-NOTICES.txt" --target "${TARGET}" "${qt_args[@]}")
    chmod 0644 "${DEST}/THIRD-PARTY-NOTICES.txt"
fi
