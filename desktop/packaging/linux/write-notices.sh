#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Writes the license and notices a Linux package ships into a folder:
#   LICENSE                  NectarLink's license, the GPL version 3
#   THIRD-PARTY-NOTICES.txt  what the package includes, under which terms
#                            (cargo xtask notices: the crates, Qt, ICU, the
#                            FFmpeg adapters, fonts and icons)
#
#   write-notices.sh FOLDER [ARCH]
#
# NOTICES: a notices file already written, used as is (test-install.sh).

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/../../.." && pwd)"
DEST="${1:?usage: write-notices.sh FOLDER [ARCH]}"
ARCH="${2:-$(uname -m)}"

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
    (cd "${REPO_ROOT}" && cargo xtask notices "${DEST}/THIRD-PARTY-NOTICES.txt" --target "${TARGET}")
    chmod 0644 "${DEST}/THIRD-PARTY-NOTICES.txt"
fi
