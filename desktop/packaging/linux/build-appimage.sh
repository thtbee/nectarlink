#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
# Builds an AppDir layout (including bundled Qt 6 runtime libraries, plugins,
# and QML modules) and invokes appimagetool (if present in PATH) to produce
# dist/Nectarlink-<version>-<arch>.AppImage.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/../../.." && pwd)"
DESKTOP_DIR="${REPO_ROOT}/desktop/app"

VERSION="${VERSION:-$(awk -F'"' '/^version[[:space:]]*=[[:space:]]*"/ { print $2; exit }' "${REPO_ROOT}/Cargo.toml")}"
if [[ -z "${VERSION}" ]]; then
    echo "error: could not determine version from ${REPO_ROOT}/Cargo.toml" >&2
    exit 1
fi

ARCH="${ARCH:-$(uname -m)}"

# Locate Qt 6 qmake if available so we can bundle the matching Qt 6.12+ runtime.
# Qt's folder for this architecture, as aqtinstall names it.
case "${ARCH}" in
    aarch64|arm64) QT_ARCH_DIR=gcc_arm64 ;;
    *) QT_ARCH_DIR=gcc_64 ;;
esac
if [[ -z "${QMAKE:-}" ]]; then
    if [[ -n "${QT_ROOT_DIR:-}" && -x "${QT_ROOT_DIR}/bin/qmake" ]]; then
        export QMAKE="${QT_ROOT_DIR}/bin/qmake"
    elif [[ -x "${REPO_ROOT}/.qt6-sysroot/6.12.0/${QT_ARCH_DIR}/bin/qmake" ]]; then
        export QMAKE="${REPO_ROOT}/.qt6-sysroot/6.12.0/${QT_ARCH_DIR}/bin/qmake"
    elif command -v qmake6 >/dev/null 2>&1; then
        export QMAKE="$(command -v qmake6)"
    elif command -v qmake >/dev/null 2>&1; then
        export QMAKE="$(command -v qmake)"
    fi
fi

BIN_PATH="${BIN_PATH:-${REPO_ROOT}/target/release/nectarlink-desktop}"
if [[ ! -f "${BIN_PATH}" ]]; then
    echo "Building nectarlink-desktop (release)..."
    (cd "${REPO_ROOT}" && cargo build --release -p nectarlink-desktop -p nectarlink-mcp)
fi

STAGE_DIR="$(mktemp -d -t nectarlink-appimage-XXXXXX)"
trap 'rm -rf "${STAGE_DIR}"' EXIT

bash "${SCRIPT_DIR}/build-translations.sh" "${STAGE_DIR}/translations"

APPDIR="${STAGE_DIR}/NectarLink.AppDir"
mkdir -p \
    "${APPDIR}/usr/bin" \
    "${APPDIR}/usr/lib" \
    "${APPDIR}/usr/share/nectarlink" \
    "${APPDIR}/usr/share/applications" \
    "${APPDIR}/usr/share/metainfo"

install -m 0755 "${BIN_PATH}" "${APPDIR}/usr/bin/nectarlink-desktop"
AGENT_PATH="${AGENT_PATH:-$(dirname "${BIN_PATH}")/nectarlink-agent}"
[[ ! -f "${AGENT_PATH}" ]] || install -m 0755 "${AGENT_PATH}" "${APPDIR}/usr/bin/nectarlink-agent"
for adapter in "$(dirname "${BIN_PATH}")"/libnectarlink-video-ffmpeg*.so; do
    [[ ! -f "${adapter}" ]] || install -m 0755 "${adapter}" "${APPDIR}/usr/bin/"
done

for qm in "${STAGE_DIR}"/translations/nectarlink_*.qm; do
    if [[ -f "${qm}" ]]; then
        install -m 0644 "${qm}" "${APPDIR}/usr/share/nectarlink/$(basename "${qm}")"
    fi
done

# The AppImage's own desktop entry also names it for AppImage managers (#672);
# the .deb and .rpm keep the plain one.
awk -v version="${VERSION}" -v arch="${ARCH}" '
    { print }
    /^\[Desktop Entry\]$/ { in_entry = 1; next }
    in_entry && /^StartupWMClass=/ {
        print "X-AppImage-Name=NectarLink"
        print "X-AppImage-Version=" version
        print "X-AppImage-Arch=" arch
        print "X-AppImage-Homepage=https://github.com/offhive/nectarlink"
        print "X-AppImage-UpdateURL=https://github.com/offhive/nectarlink"
        in_entry = 0
    }
' "${SCRIPT_DIR}/nectarlink.desktop" > "${STAGE_DIR}/nectarlink.desktop"
install -m 0644 "${STAGE_DIR}/nectarlink.desktop" "${APPDIR}/usr/share/applications/nectarlink.desktop"
install -m 0644 "${STAGE_DIR}/nectarlink.desktop" "${APPDIR}/nectarlink.desktop"
install -m 0644 "${SCRIPT_DIR}/org.nectarlink.desktop.metainfo.xml" "${APPDIR}/usr/share/metainfo/org.nectarlink.desktop.metainfo.xml"

bash "${SCRIPT_DIR}/install-icons.sh" "${APPDIR}/usr/share/icons/hicolor"
# The AppImage's own icon, at its top level.
install -m 0644 "${REPO_ROOT}/assets/brand/icon.svg" "${APPDIR}/nectarlink.svg"
install -m 0644 "${APPDIR}/usr/share/icons/hicolor/512x512/apps/nectarlink.png" "${APPDIR}/nectarlink.png"

# The Qt install the copy came from and where it went, for the notices.
QT_NOTICES=()
bundle_qt_runtime() {
    local qmake_bin="${QMAKE:-}"
    if [[ -z "${qmake_bin}" || ! -x "${qmake_bin}" ]]; then
        return 0
    fi
    local qt_libs
    qt_libs="$("${qmake_bin}" -query QT_INSTALL_LIBS 2>/dev/null || true)"
    if [[ -z "${qt_libs}" || ! -d "${qt_libs}" ]]; then
        return 0
    fi

    echo "Bundling Qt runtime from ${qt_libs}..."
    mkdir -p "${APPDIR}/usr/lib" "${APPDIR}/usr/plugins" "${APPDIR}/usr/qml"

    # Only what the app loads (qt-bundle.sh lists it).
    bash "${SCRIPT_DIR}/qt-bundle.sh" "${qmake_bin}" "${APPDIR}/usr/lib" "${APPDIR}/usr/plugins" "${APPDIR}/usr/qml"
    QT_NOTICES=("$("${qmake_bin}" -query QT_INSTALL_PREFIX)" "${APPDIR}/usr")

    cat > "${APPDIR}/usr/bin/qt.conf" <<'QTEOF'
[Paths]
Prefix = ..
Libraries = lib
Plugins = plugins
Qml2Imports = qml
QTEOF
}

bundle_qt_runtime
bash "${SCRIPT_DIR}/write-notices.sh" "${APPDIR}/usr/share/doc/nectarlink" "${ARCH}" "${QT_NOTICES[@]}"

# Qt's X11 plugin links these small libraries, which many desktops don't have:
# without one the app ends before it opens a window (#1595). The .deb and .rpm
# depend on them and install.sh installs them; an AppImage has to bring them.
# Not libxkbcommon-x11, which has to match the system's own libxkbcommon.
XCB_LIBS=(
    libxcb-cursor0:libxcb-cursor.so.0
    libxcb-icccm4:libxcb-icccm.so.4
    libxcb-image0:libxcb-image.so.0
    libxcb-keysyms1:libxcb-keysyms.so.1
    libxcb-render-util0:libxcb-render-util.so.0
    libxcb-util1:libxcb-util.so.1
)
bundle_xcb_libs() {
    local entry package soname file license
    local notices="${APPDIR}/usr/share/doc/nectarlink/THIRD-PARTY-NOTICES.txt"
    if ! command -v dpkg-query >/dev/null 2>&1; then
        echo "warning: not on Debian or Ubuntu; this AppImage needs the system's xcb-util libraries" >&2
        return 0
    fi
    for entry in "${XCB_LIBS[@]}"; do
        package="${entry%%:*}"
        soname="${entry#*:}"
        file="$(dpkg-query -L "${package}" | awk -v name="/${soname}" \
            'substr($0, length($0) - length(name) + 1) == name { print }')"
        license="/usr/share/doc/${package}/copyright"
        if [[ ! -f "${file}" || ! -s "${license}" ]]; then
            echo "error: ${package} doesn't have ${soname} and its license" >&2
            exit 1
        fi
        install -m 0644 "${file}" "${APPDIR}/usr/lib/${soname}"
        printf '\n%s\n%s\n\n' "${soname}" "$(printf '%*s' "${#soname}" '' | tr ' ' '-')" >> "${notices}"
        cat "${license}" >> "${notices}"
    done
}
if [[ ${#QT_NOTICES[@]} -gt 0 ]]; then
    bundle_xcb_libs
fi

cat > "${APPDIR}/AppRun" <<'EOF'
#!/usr/bin/env sh
HERE="$(dirname "$(readlink -f "$0")")"
export PATH="${HERE}/usr/bin:${PATH}"
export LD_LIBRARY_PATH="${HERE}/usr/lib${LD_LIBRARY_PATH:+:${LD_LIBRARY_PATH}}"
export QT_PLUGIN_PATH="${HERE}/usr/plugins${QT_PLUGIN_PATH:+:${QT_PLUGIN_PATH}}"
export QML2_IMPORT_PATH="${HERE}/usr/qml${QML2_IMPORT_PATH:+:${QML2_IMPORT_PATH}}"
# This Qt can't load the distribution's Fcitx plugin, built for its own Qt:
# when Fcitx is asked for, IBus's plugin, which Fcitx 5 also answers.
im="${QT_IM_MODULES:-${QT_IM_MODULE:-}}"
case ";${im};" in
    *";ibus;"*) ;;
    *";fcitx"*) export QT_IM_MODULES="${im};ibus" ;;
esac
exec "${HERE}/usr/bin/nectarlink-desktop" "$@"
EOF
chmod 0755 "${APPDIR}/AppRun"

OUT_DIR="${OUT_DIR:-${REPO_ROOT}/dist}"
mkdir -p "${OUT_DIR}"
# A canary is published as Nectarlink-canary-<arch>.AppImage: named so here
# already, its .zsync points at the file the canary release has.
case "${VERSION}" in
    *+canary*) OUT_APPIMAGE="${OUT_DIR}/Nectarlink-canary-${ARCH}.AppImage" ;;
    *) OUT_APPIMAGE="${OUT_DIR}/Nectarlink-${VERSION}-${ARCH}.AppImage" ;;
esac

if ! command -v appimagetool >/dev/null 2>&1; then
    echo "appimagetool not found in PATH; AppDir staged at ${APPDIR}" >&2
    exit 1
fi
# APPIMAGE_RUNTIME: a runtime file checked beforehand (the release workflow
# pins one). Without it appimagetool downloads the latest runtime itself.
runtime_args=()
if [[ -n "${APPIMAGE_RUNTIME:-}" ]]; then
    runtime_args=(--runtime-file "${APPIMAGE_RUNTIME}")
fi
# Update information (#672): AppImageUpdate and AppImage managers look for a
# newer build of the same channel in GitHub Releases, by its .zsync file.
# Releases follow the latest release and canaries the one canary release.
# Nightlies get none: GitHub's newest pre-release is usually the canary, so
# "latest-pre" would move a Nightly onto canaries. The app's own updater
# keeps Nightlies current.
REPOSITORY="${GITHUB_REPOSITORY:-offhive/nectarlink}"
case "${VERSION}" in
    *+canary*) update_tag="canary" ;;
    *-*) update_tag="" ;;
    *) update_tag="latest" ;;
esac
update_args=()
if [[ -n "${update_tag}" ]]; then
    UPDATE_INFO="gh-releases-zsync|${REPOSITORY%%/*}|${REPOSITORY#*/}|${update_tag}|Nectarlink-*-${ARCH}.AppImage.zsync"
    update_args=(-u "${UPDATE_INFO}")
fi
# zstd, appimagetool's default, at level 19 instead of 15: smaller, and just
# as fast to unpack at start. appimagetool's 128K blocks stay, since bigger
# ones make the app start slower.
comp_args=(--comp zstd --mksquashfs-opt=-Xcompression-level --mksquashfs-opt=19)
rm -f "${OUT_APPIMAGE}.zsync"
ARCH="${ARCH}" appimagetool "${runtime_args[@]}" "${comp_args[@]}" "${update_args[@]}" "${APPDIR}" "${OUT_APPIMAGE}"
# appimagetool (1.9) writes the .zsync beside it; an older one may need
# zsyncmake, and the workflow checks it's there.
if [[ -n "${update_tag}" && ! -f "${OUT_APPIMAGE}.zsync" ]]; then
    if command -v zsyncmake >/dev/null 2>&1; then
        (cd "${OUT_DIR}" && zsyncmake -u "$(basename "${OUT_APPIMAGE}")" -o "$(basename "${OUT_APPIMAGE}").zsync" "$(basename "${OUT_APPIMAGE}")")
    else
        echo "warning: zsyncmake not found; no .zsync for ${OUT_APPIMAGE}" >&2
    fi
fi
echo "Built ${OUT_APPIMAGE}"
