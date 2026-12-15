#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Checks every program and library a Linux package ships finds the libraries
# it links: the app, the agent, and each bundled Qt library, plugin and QML
# plugin, against the package's own lib folder and the system. Run in a clean
# system with the package's dependencies installed (CI installs the .deb in
# Ubuntu 24.04, the oldest it supports). The packages ship only what the app
# loads (qt-bundle.sh); this catches a library left out that something kept
# still links.
#
#   check-libraries.sh FOLDER   the folder with lib/, plugins/ and qml/
#                               (/usr/lib/nectarlink, the unpacked tarball,
#                               the AppImage's usr/)

set -euo pipefail

DIR="$(cd "${1:?usage: check-libraries.sh FOLDER}" && pwd)"
checked=0
missing=""
while IFS= read -r -d '' file; do
    case "${file}" in
        # Optional, loaded only when what they need is there: the FFmpeg
        # video adapters (one per libavcodec version), Qt's GTK theme and its
        # embedded (eglfs) display plugin.
        */libnectarlink-video-ffmpeg*.so | */platformthemes/libqgtk3.so | */platforms/libqeglfs.so) continue ;;
    esac
    head -c 4 "${file}" | grep -q 'ELF' || continue
    checked=$((checked + 1))
    unresolved="$(LD_LIBRARY_PATH="${DIR}/lib" ldd "${file}" 2>&1 | grep 'not found' | sed "s|^|${file#"${DIR}"/}:|" || true)"
    [[ -z "${unresolved}" ]] || missing+="${unresolved}"$'\n'
done < <(find "${DIR}" -type f \( -name '*.so' -o -name '*.so.*' -o -name 'nectarlink-desktop' -o -name 'nectarlink-agent' \) -print0)

if [[ "${checked}" -eq 0 ]]; then
    echo "error: no programs or libraries in ${DIR}" >&2
    exit 1
fi
if [[ -n "${missing}" ]]; then
    echo "error: these don't find a library they link:" >&2
    echo "${missing}" >&2
    exit 1
fi
echo "All ${checked} programs and libraries in ${DIR} find what they link"
