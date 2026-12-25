#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
# Builds LayerShellQt (KDE), which docks the Island, the Shelf and the laser
# dot on Wayland desktops with layer-shell, against the Qt the packages bundle,
# and puts it in that Qt's lib and plugins folders. qt-bundle.sh then copies
# it into every package with the rest of Qt. Run it before the package scripts.
#
#   QMAKE or QT_ROOT_DIR       the Qt to build for and put it in
#   LAYER_SHELL_QT_CACHE       a folder to keep the source archive in
#
# It uses Qt's private Wayland classes, so a copy works only with the Qt it was
# built for: a distribution's can't be bundled. Built here without its own
# CMake files, which need KDE's build modules and also make a QML module the
# app doesn't use. The app finds the plugin when it runs (linux_layer_shell.cpp),
# so nothing links it and a system without layer-shell never loads it.
#
# Needs a C++20 compiler, wayland-scanner, wayland-protocols, and the headers
# of libwayland, xkbcommon and OpenGL.
set -euo pipefail

VERSION=6.8.4
CHECKSUM=56a82dfa65ac139561bc27c68768746ba4ad521eb85112b3c41308bf301c9130

qmake="${QMAKE:-${QT_ROOT_DIR:+${QT_ROOT_DIR}/bin/qmake}}"
if [[ -z "${qmake}" || ! -x "${qmake}" ]]; then
    echo "error: set QMAKE or QT_ROOT_DIR to the Qt the packages bundle" >&2
    exit 1
fi
qt_version="$("${qmake}" -query QT_VERSION)"
qt_headers="$("${qmake}" -query QT_INSTALL_HEADERS)"
qt_libs="$("${qmake}" -query QT_INSTALL_LIBS)"
qt_plugins="$("${qmake}" -query QT_INSTALL_PLUGINS)"
qt_tools="$("${qmake}" -query QT_INSTALL_LIBEXECS)"
if [[ "${qt_libs}" == /usr/* ]]; then
    echo "error: ${qmake} is the system's Qt, which has the distribution's LayerShellQt" >&2
    exit 1
fi

stage="$(mktemp -d -t nectarlink-layer-shell-XXXXXX)"
trap 'rm -rf "${stage}"' EXIT
cache="${LAYER_SHELL_QT_CACHE:-${stage}}"
mkdir -p "${cache}"
archive="${cache}/layer-shell-qt-${VERSION}.tar.xz"
if [[ ! -f "${archive}" ]] || ! echo "${CHECKSUM}  ${archive}" | sha256sum -c --status; then
    # KDE moves older releases to its Attic.
    curl -fsSL --retry 3 --retry-all-errors --connect-timeout 15 \
        "https://download.kde.org/stable/plasma/${VERSION}/layer-shell-qt-${VERSION}.tar.xz" -o "${archive}.tmp" ||
    curl -fsSL --retry 3 --retry-all-errors --connect-timeout 15 \
        "https://download.kde.org/Attic/plasma/${VERSION}/layer-shell-qt-${VERSION}.tar.xz" -o "${archive}.tmp"
    echo "${CHECKSUM}  ${archive}.tmp" | sha256sum -c -
    mv "${archive}.tmp" "${archive}"
fi
tar -xf "${archive}" -C "${stage}"
src="${stage}/layer-shell-qt-${VERSION}/src"
gen="${stage}/gen"
mkdir -p "${gen}"

# What KDE's build modules would write: the export macros, with the older
# calls kept, and the log category.
cat > "${gen}/layershellqt_export.h" <<'EOF'
#pragma once
#define LAYERSHELLQT_EXPORT __attribute__((visibility("default")))
#define LAYERSHELLQTINTERFACE_ENABLE_DEPRECATED_SINCE(major, minor) 1
#define LAYERSHELLQTINTERFACE_BUILD_DEPRECATED_SINCE(major, minor) 1
#define LAYERSHELLQTINTERFACE_DEPRECATED_VERSION(major, minor, text)
EOF
cat > "${gen}/layershellqt_logging.h" <<'EOF'
#pragma once
#include <QLoggingCategory>
Q_DECLARE_LOGGING_CATEGORY(LAYERSHELLQT)
EOF
cat > "${gen}/layershellqt_logging.cpp" <<'EOF'
#include "layershellqt_logging.h"
Q_LOGGING_CATEGORY(LAYERSHELLQT, "layershellqt", QtInfoMsg)
EOF

# The Wayland protocols, as Qt's qt_generate_wayland_protocol_client_sources
# does. Of xdg-shell only the interface tables, for popups.
protocols="$(pkg-config --variable=pkgdatadir wayland-protocols)"
layer_xml="${src}/wlr-layer-shell-unstable-v1.xml"
activation_xml="${protocols}/staging/xdg-activation/xdg-activation-v1.xml"
for xml in "${layer_xml}" "${activation_xml}" "${protocols}/stable/xdg-shell/xdg-shell.xml"; do
    name="$(basename "${xml}" .xml)"
    wayland-scanner --include-core-only private-code "${xml}" "${gen}/wayland-${name}-protocol.c"
done
for xml in "${layer_xml}" "${activation_xml}"; do
    name="$(basename "${xml}" .xml)"
    wayland-scanner --include-core-only client-header "${xml}" "${gen}/wayland-${name}-client-protocol.h"
    "${qt_tools}/qtwaylandscanner" client-header "${xml}" > "${gen}/qwayland-${name}.h"
    "${qt_tools}/qtwaylandscanner" client-code "${xml}" > "${gen}/qwayland-${name}.cpp"
done

includes=("-I${gen}" "-I${src}" "-I${qt_headers}")
for module in QtCore QtGui QtWaylandGlobal QtWaylandClient; do
    includes+=("-I${qt_headers}/${module}" "-I${qt_headers}/${module}/${qt_version}"
        "-I${qt_headers}/${module}/${qt_version}/${module}")
done
read -ra system_flags <<< "$(pkg-config --cflags wayland-client xkbcommon)"
read -ra system_libs <<< "$(pkg-config --libs wayland-client xkbcommon)"
cxx="${CXX:-c++}"
common=(-O2 -fPIC -fvisibility=hidden "${system_flags[@]}")
# The headers made above leave out Wayland's own (--include-core-only): Qt has them.
cxx_flags=(-std=c++20 -fvisibility-inlines-hidden -DQT_NO_DEBUG "${common[@]}" "${includes[@]}"
    -include QtWaylandClient/private/wayland-wayland-client-protocol.h)

# Qt's moc reads the headers as this compiler does.
"${cxx}" -std=c++20 -dM -E -x c++ /dev/null > "${gen}/moc_predefs.h"
moc=("${qt_tools}/moc" --include "${gen}/moc_predefs.h" "${includes[@]}")
"${moc[@]}" "${src}/interfaces/window.h" -o "${gen}/moc_window.cpp"
"${moc[@]}" "${src}/qwaylandlayersurface_p.h" -o "${gen}/moc_qwaylandlayersurface_p.cpp"
# These two are included by the sources they belong to.
"${moc[@]}" "${src}/qwaylandxdgactivationv1_p.h" -o "${gen}/moc_qwaylandxdgactivationv1_p.cpp"
"${moc[@]}" "${src}/qwaylandlayershellintegrationplugin.cpp" -o "${gen}/qwaylandlayershellintegrationplugin.moc"

objects=()
for file in "${gen}"/wayland-*-protocol.c; do
    "${CC:-cc}" "${common[@]}" -c "${file}" -o "${file%.c}.o"
    objects+=("${file%.c}.o")
done
for file in "${src}/interfaces/window.cpp" "${src}/qwaylandlayersurface.cpp" \
    "${src}/qwaylandlayershellintegration.cpp" "${src}/qwaylandxdgactivationv1.cpp" \
    "${gen}/moc_window.cpp" "${gen}/moc_qwaylandlayersurface_p.cpp" "${gen}/layershellqt_logging.cpp" \
    "${gen}"/qwayland-*.cpp; do
    object="${gen}/$(basename "${file}" .cpp).o"
    "${cxx}" "${cxx_flags[@]}" -c "${file}" -o "${object}"
    objects+=("${object}")
done

# Beside Qt's own libraries, and found the way Qt's plugins find those.
qt_link=("-L${qt_libs}" -lQt6WaylandClient -lQt6Gui -lQt6Core "${system_libs[@]}")
link=(-shared -s '-Wl,--no-undefined' '-Wl,--as-needed')
library=libLayerShellQtInterface.so
# $ORIGIN is for the loader, not the shell.
# shellcheck disable=SC2016
"${cxx}" "${link[@]}" "-Wl,-soname,${library}.6" '-Wl,-rpath,$ORIGIN' \
    "${objects[@]}" "${qt_link[@]}" -o "${stage}/${library}.${VERSION}"
ln -s "${library}.${VERSION}" "${stage}/${library}.6"
"${cxx}" "${cxx_flags[@]}" -c "${src}/qwaylandlayershellintegrationplugin.cpp" -o "${gen}/plugin.o"
# shellcheck disable=SC2016
"${cxx}" "${link[@]}" '-Wl,-rpath,$ORIGIN/../../lib' \
    "${gen}/plugin.o" "${stage}/${library}.6" "${qt_link[@]}" -o "${stage}/liblayer-shell.so"

rm -f "${qt_libs}/${library}".*
cp -a "${stage}/${library}.6" "${stage}/${library}.${VERSION}" "${qt_libs}/"
mkdir -p "${qt_plugins}/wayland-shell-integration"
install -m 0755 "${stage}/liblayer-shell.so" "${qt_plugins}/wayland-shell-integration/liblayer-shell.so"

# The app loads the plugin and asks for this one function by name
# (linux_layer_shell.cpp). Loading it now also finds every symbol it needs in
# this Qt, private ones too.
python3 - "${qt_plugins}/wayland-shell-integration/liblayer-shell.so" <<'EOF'
import ctypes
import os
import sys

ctypes.CDLL(sys.argv[1], mode=os.RTLD_NOW)["_ZN12LayerShellQt6Window3getEP7QWindow"]
EOF
echo "Built LayerShellQt ${VERSION} for Qt ${qt_version} in ${qt_libs}"
