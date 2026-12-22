#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copies the parts of a Qt 6 install the app loads into a package: the
# libraries, plugins and QML modules named below, and nothing else.
#
#   qt-bundle.sh QMAKE LIB_DIR PLUGIN_DIR QML_DIR
#   qt-bundle.sh --qml-modules     prints the QML modules it copies
#   qt-bundle.sh --plugin-files    prints the single plugins it copies
#
# The lists are what the app's QML imports (desktop/app/qml), what those
# modules import in turn, and the plugins Qt loads at run time. Left out:
# the Controls styles other than Fusion (Qt's style on Linux) and Basic
# (the one every style builds on), which only QtQuick.Dialogs' own dialog
# ever draws with; Qt's QML tooling (QmlCompiler, ShaderTools: shaders are
# compiled when the app is built); modules nothing imports (Particles,
# VectorImage, XmlListModel, LocalStorage, QtCore, ...); the TLS plugins, for
# Qt's own networking the app doesn't use; and type descriptions and build
# files only Qt's tools read. CI installs the .deb in a clean Ubuntu and
# checks every library and plugin finds what it links (ldd), and
# scripts/check-qml-modules.py checks the QML modules here have every module
# they import.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/../../.." && pwd)"

# Libraries, by name: each one's versioned files (libQt6Core.so.6, ...).
QT_LIBS=(
    Qt6Core Qt6Gui Qt6Widgets Qt6DBus Qt6Network Qt6OpenGL Qt6Svg
    Qt6XcbQpa Qt6WaylandClient Qt6WlShellIntegration Qt6WaylandEglClientHwIntegration
    Qt6Qml Qt6QmlMeta Qt6QmlModels Qt6QmlWorkerScript
    Qt6Quick Qt6QuickLayouts Qt6QuickShapes Qt6QuickEffects Qt6QuickTemplates2
    Qt6QuickControls2 Qt6QuickControls2Impl
    Qt6QuickControls2Basic Qt6QuickControls2BasicStyleImpl
    Qt6QuickControls2Fusion Qt6QuickControls2FusionStyleImpl
    Qt6QuickDialogs2 Qt6QuickDialogs2QuickImpl Qt6QuickDialogs2Utils
    Qt6LabsFolderListModel
    icui18n icuuc icudata
)

# Plugin folders, whole: X11 and Wayland with their integrations, every
# display plugin (the embedded ones too, for a bare console), the desktop's
# theme and portal (file dialogs on Wayland and in Flatpak-style sandboxes),
# the image formats photos and thumbnails load (JPEG, GIF), and SVG icons,
# which the tray's are.
QT_PLUGIN_DIRS=(
    platforms
    platformthemes
    wayland-decoration-client
    wayland-graphics-integration-client
    wayland-shell-integration
    xcbglintegrations
    imageformats
    iconengines
)

# Single plugins, which this Qt must have: typing through an input method.
# IBus's carries Chinese, Japanese, Korean and other input methods to the
# app; compose does dead keys and the Compose key without one. Fcitx 5's own
# Qt plugin comes with the distribution, built for its Qt, and can't load
# into this private copy; but Fcitx 5 also answers IBus's D-Bus protocol, so
# IBus's plugin covers both (the launchers ask for it when QT_IM_MODULE names
# Fcitx). Anything else in Qt's folder (the virtual keyboard's, when it's
# installed) isn't bundled.
QT_PLUGIN_FILES=(
    platforminputcontexts/libibusplatforminputcontextplugin.so
    platforminputcontexts/libcomposeplatforminputcontextplugin.so
)

# QML modules: the app's imports (QtQuick, Window, Shapes, Effects, Layouts,
# Dialogs, QtQml.Models), what they import, and what QtQuick.Dialogs' own
# dialog loads (Controls with Fusion and Basic, Templates, the folder model).
QT_QML_MODULES=(
    QtQml
    QtQml/Models
    QtQml/WorkerScript
    QtQuick
    QtQuick/Window
    QtQuick/Shapes
    QtQuick/Effects
    QtQuick/Layouts
    QtQuick/Templates
    QtQuick/Dialogs
    QtQuick/Dialogs/quickimpl
    QtQuick/Controls
    QtQuick/Controls/impl
    QtQuick/Controls/Basic
    QtQuick/Controls/Basic/impl
    QtQuick/Controls/Fusion
    QtQuick/Controls/Fusion/impl
    Qt/labs/folderlistmodel
)

# The ICU the notices' license text is for (LICENSES/ICU-73.txt).
ICU_MAJOR=73

if [[ "${1:-}" == "--qml-modules" ]]; then
    printf '%s\n' "${QT_QML_MODULES[@]}"
    exit 0
fi
if [[ "${1:-}" == "--plugin-files" ]]; then
    printf '%s\n' "${QT_PLUGIN_FILES[@]}"
    exit 0
fi

QMAKE_BIN="${1:?usage: qt-bundle.sh QMAKE LIB_DIR PLUGIN_DIR QML_DIR}"
LIB_DEST="${2:?usage: qt-bundle.sh QMAKE LIB_DIR PLUGIN_DIR QML_DIR}"
PLUGIN_DEST="${3:?usage: qt-bundle.sh QMAKE LIB_DIR PLUGIN_DIR QML_DIR}"
QML_DEST="${4:?usage: qt-bundle.sh QMAKE LIB_DIR PLUGIN_DIR QML_DIR}"

qt_libs="$("${QMAKE_BIN}" -query QT_INSTALL_LIBS 2>/dev/null || true)"
qt_plugins="$("${QMAKE_BIN}" -query QT_INSTALL_PLUGINS 2>/dev/null || true)"
qt_qml="$("${QMAKE_BIN}" -query QT_INSTALL_QML 2>/dev/null || true)"
for dir in "${qt_libs}" "${qt_plugins}" "${qt_qml}"; do
    if [[ -z "${dir}" || ! -d "${dir}" ]]; then
        echo "error: ${QMAKE_BIN} names no Qt install (libraries, plugins, QML)" >&2
        exit 1
    fi
done
mkdir -p "${LIB_DEST}" "${PLUGIN_DEST}" "${QML_DEST}"

# A library this Qt doesn't have is left to CI's ldd check: Qt builds differ
# in which they split out (WaylandEglClientHwIntegration is gone in 6.12).
for lib in "${QT_LIBS[@]}"; do
    if compgen -G "${qt_libs}/lib${lib}.so.*" >/dev/null; then
        cp -a "${qt_libs}/lib${lib}.so."* "${LIB_DEST}/"
    fi
done
if compgen -G "${LIB_DEST}/libicuuc.so.*" >/dev/null && [[ ! -e "${LIB_DEST}/libicuuc.so.${ICU_MAJOR}" ]]; then
    echo "error: this Qt's ICU isn't version ${ICU_MAJOR}, whose license the notices carry:" \
        "put the new version's license in LICENSES/ and tools/xtask/src/notices.rs, then" \
        "update ICU_MAJOR here" >&2
    exit 1
fi

for plug_dir in "${QT_PLUGIN_DIRS[@]}"; do
    if [[ -d "${qt_plugins}/${plug_dir}" ]]; then
        cp -a "${qt_plugins}/${plug_dir}" "${PLUGIN_DEST}/"
    fi
done
# SVG as a picture format: the tray's SVG icons go through iconengines, and
# the app shows only photo formats.
rm -f "${PLUGIN_DEST}/imageformats/libqsvg.so"
echo "Qt's input method plugins:" "${qt_plugins}"/platforminputcontexts/*
for plugin in "${QT_PLUGIN_FILES[@]}"; do
    if [[ ! -f "${qt_plugins}/${plugin}" ]]; then
        echo "error: Qt has no ${plugin} (${qt_plugins}/${plugin})" >&2
        exit 1
    fi
    mkdir -p "${PLUGIN_DEST}/$(dirname "${plugin}")"
    cp -a "${qt_plugins}/${plugin}" "${PLUGIN_DEST}/${plugin}"
done

# copy_qml_module <module path>: the module's own files, without the ones
# only Qt's tools read; a folder inside it only when it isn't a module of its
# own (those are listed by themselves), such as Dialogs' qml/ sources.
copy_qml_module() {
    local module="$1" src="${qt_qml}/$1" dst="${QML_DEST}/$1" entry name
    if [[ ! -f "${src}/qmldir" ]]; then
        echo "error: Qt has no QML module ${module} (${src}/qmldir)" >&2
        exit 1
    fi
    mkdir -p "${dst}"
    for entry in "${src}"/*; do
        name="$(basename "${entry}")"
        if [[ -d "${entry}" ]]; then
            case "${name}" in designer | objects-*) continue ;; esac
            [[ -z "$(find "${entry}" -name qmldir -print -quit)" ]] || continue
            cp -a "${entry}" "${dst}/"
        else
            case "${name}" in *.qmltypes | *.a | *.o | *.prl | *.cmake) continue ;; esac
            cp -a "${entry}" "${dst}/"
        fi
    done
}
for module in "${QT_QML_MODULES[@]}"; do
    copy_qml_module "${module}"
done
find "${QML_DEST}" \( -name '*.qmltypes' -o -name '*.a' -o -name '*.o' \) -type f -delete
# Dialogs' QML for the styles left out (+Material/...), chosen only with that style.
for style in FluentWinUI3 Imagine Material Universal Windows iOS macOS; do
    find "${QML_DEST}" -type d -name "+${style}" -prune -exec rm -rf {} +
done

python3 "${REPO_ROOT}/scripts/check-qml-modules.py" --qml "${QML_DEST}" --os linux \
    --app-qml "${REPO_ROOT}/desktop/app/qml"
