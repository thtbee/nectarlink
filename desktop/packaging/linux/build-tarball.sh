#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
# Builds a portable Linux tarball for NectarLink Desktop:
#   dist/Nectarlink-<version>-linux-<arch>.tar.gz
# including install.sh and uninstall.sh helper scripts.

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
# Locate Qt 6 qmake if available so we can bundle a private Qt 6.12+ runtime
# when built against a non-system Qt SDK (e.g. aqtinstall on Ubuntu 24.04).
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
    fi
fi

BIN_PATH="${BIN_PATH:-${REPO_ROOT}/target/release/nectarlink-desktop}"
if [[ ! -f "${BIN_PATH}" ]]; then
    echo "Building nectarlink-desktop (release)..."
    (cd "${REPO_ROOT}" && cargo build --release -p nectarlink-desktop -p nectarlink-mcp)
fi

STAGE_DIR="$(mktemp -d -t nectarlink-tar-XXXXXX)"
trap 'rm -rf "${STAGE_DIR}"' EXIT

bash "${SCRIPT_DIR}/build-translations.sh" "${STAGE_DIR}/translations"

BUNDLE_NAME="Nectarlink-${VERSION}-linux-${ARCH}"
BUNDLE_DIR="${STAGE_DIR}/${BUNDLE_NAME}"
mkdir -p "${BUNDLE_DIR}/share/applications" "${BUNDLE_DIR}/share/metainfo"

install -m 0755 "${BIN_PATH}" "${BUNDLE_DIR}/nectarlink-desktop"
AGENT_PATH="${AGENT_PATH:-$(dirname "${BIN_PATH}")/nectarlink-agent}"
[[ ! -f "${AGENT_PATH}" ]] || install -m 0755 "${AGENT_PATH}" "${BUNDLE_DIR}/nectarlink-agent"
for adapter in "$(dirname "${BIN_PATH}")"/libnectarlink-video-ffmpeg*.so; do
    [[ ! -f "${adapter}" ]] || install -m 0755 "${adapter}" "${BUNDLE_DIR}/"
done
printf '%s\n' "${VERSION}" > "${BUNDLE_DIR}/VERSION"
install -m 0755 "${SCRIPT_DIR}/open-firewall.sh" "${BUNDLE_DIR}/open-firewall.sh"
# Beside the program, where the app looks first and install.sh copies them
# from: one copy of each.
for qm in "${STAGE_DIR}"/translations/nectarlink_*.qm; do
    [[ ! -f "${qm}" ]] || install -m 0644 "${qm}" "${BUNDLE_DIR}/$(basename "${qm}")"
done
install -m 0644 "${SCRIPT_DIR}/nectarlink.desktop" "${BUNDLE_DIR}/share/applications/nectarlink.desktop"
install -m 0644 "${SCRIPT_DIR}/org.nectarlink.desktop.metainfo.xml" "${BUNDLE_DIR}/share/metainfo/org.nectarlink.desktop.metainfo.xml"

bash "${SCRIPT_DIR}/install-icons.sh" "${BUNDLE_DIR}/share/icons/hicolor"
bash "${SCRIPT_DIR}/install-plasma-widget.sh" "${BUNDLE_DIR}/share"

# The Qt install a private copy came from and where it went, for the notices.
QT_NOTICES=()
bundle_private_qt_if_needed() {
    local qmake_bin="${QMAKE:-}"
    if [[ -z "${qmake_bin}" || ! -x "${qmake_bin}" ]]; then
        return 0
    fi
    local qt_libs
    qt_libs="$("${qmake_bin}" -query QT_INSTALL_LIBS 2>/dev/null || true)"
    if [[ -z "${qt_libs}" || "${qt_libs}" == /usr/* ]]; then
        return 0
    fi

    echo "Bundling private Qt runtime from ${qt_libs} into tarball..."
    mkdir -p "${BUNDLE_DIR}/lib" "${BUNDLE_DIR}/plugins" "${BUNDLE_DIR}/qml"

    # Only what the app loads (qt-bundle.sh lists it).
    bash "${SCRIPT_DIR}/qt-bundle.sh" "${qmake_bin}" "${BUNDLE_DIR}/lib" "${BUNDLE_DIR}/plugins" "${BUNDLE_DIR}/qml"
    QT_NOTICES=("$("${qmake_bin}" -query QT_INSTALL_PREFIX)" "${BUNDLE_DIR}")

    cat > "${BUNDLE_DIR}/qt.conf" <<'QTEOF'
[Paths]
Prefix = .
Libraries = lib
Plugins = plugins
Qml2Imports = qml
QTEOF
}

bundle_private_qt_if_needed
bash "${SCRIPT_DIR}/write-notices.sh" "${BUNDLE_DIR}" "${ARCH}" "${QT_NOTICES[@]}"

cat > "${BUNDLE_DIR}/install.sh" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail

SELF_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

if [[ "${EUID:-$(id -u)}" -eq 0 ]]; then
    PREFIX="/opt/nectarlink"
    BIN_LINK="/usr/local/bin/nectarlink-desktop"
    APPS_DIR="/usr/share/applications"
    META_DIR="/usr/share/metainfo"
    ICON_ROOT="/usr/share/icons/hicolor"
    WIDGETS_DIR="/usr/share/plasma/plasmoids"
else
    PREFIX="${XDG_DATA_HOME:-$HOME/.local/share}/nectarlink-app"
    BIN_LINK="${HOME}/.local/bin/nectarlink-desktop"
    APPS_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
    META_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/metainfo"
    ICON_ROOT="${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor"
    WIDGETS_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/plasma/plasmoids"
fi

mkdir -p "${PREFIX}" "$(dirname "${BIN_LINK}")" "${APPS_DIR}" "${META_DIR}" "${ICON_ROOT}"
# An update that was cut off while its files took their place: those first.
[[ ! -f "${PREFIX}/.ready/.finish" ]] || sh "${PREFIX}/.ready/.finish" || true
# All of it is copied beside the version before first, and then takes its place by
# renaming: a full disk stops it here, with that version still whole.
NEW="${PREFIX}/.new"
rm -rf "${NEW}"
trap 'rm -rf "${NEW}"' EXIT
mkdir "${NEW}"
install -m 0755 "${SELF_DIR}/nectarlink-desktop" "${NEW}/nectarlink-desktop"
[[ ! -f "${SELF_DIR}/nectarlink-agent" ]] || install -m 0755 "${SELF_DIR}/nectarlink-agent" "${NEW}/nectarlink-agent"
for adapter in "${SELF_DIR}"/libnectarlink-video-ffmpeg*.so; do
    [[ ! -f "${adapter}" ]] || install -m 0755 "${adapter}" "${NEW}/"
done
for file in VERSION qt.conf LICENSE THIRD-PARTY-NOTICES.txt; do
    [[ ! -f "${SELF_DIR}/${file}" ]] || install -m 0644 "${SELF_DIR}/${file}" "${NEW}/${file}"
done
for dir in lib plugins qml; do
    # Owned by whoever installs: root's copy must not stay writable by the
    # user who unpacked it, since every user on the PC runs these libraries.
    [[ ! -d "${SELF_DIR}/${dir}" ]] || cp -a --no-preserve=ownership "${SELF_DIR}/${dir}" "${NEW}/${dir}"
done
for qm in "${SELF_DIR}"/nectarlink_*.qm; do
    [[ ! -f "${qm}" ]] || install -m 0644 "${qm}" "${NEW}/$(basename "${qm}")"
done
# Puts it in its place. Once it's called .ready it's whole, so whatever ends this in the
# middle (a power cut, signing out), doing it again gets it done: the next start does, or the next install.
cat > "${NEW}/.finish" <<'FINISHEOF'
finish() {
    trap '' HUP INT TERM
    cd "$(dirname "$0")/.." && mkdir -p .old || return
    for item in .ready/*; do
        [ -e "${item}" ] || continue
        name="${item#.ready/}"
        # A folder can't take another's place.
        if [ -d "${item}" ] && [ -e "${name}" ]; then mv -T "${name}" ".old/${name}" || return; fi
        mv -fT "${item}" "${name}" || return
    done
    rm -rf .old
    rm -rf .ready
}
{ finish; exit; }
FINISHEOF
# On the disk before it's in use, or a power cut could leave empty files.
sync -f "${NEW}" 2>/dev/null || true
if [[ -d "${NEW}/lib" ]]; then
    # Before the files, so it can finish what's cut off there. Renamed into place: an earlier
    # install may have left a symlink here, and writing through it would overwrite the real
    # binary with this wrapper.
    rm -f "${BIN_LINK}.new"
    cat > "${BIN_LINK}.new" <<WRAPEOF
#!/usr/bin/env sh
[ ! -f "${PREFIX}/.ready/.finish" ] || sh "${PREFIX}/.ready/.finish" 2>/dev/null
export LD_LIBRARY_PATH="${PREFIX}/lib\${LD_LIBRARY_PATH:+:\${LD_LIBRARY_PATH}}"
export QT_PLUGIN_PATH="${PREFIX}/plugins\${QT_PLUGIN_PATH:+:\${QT_PLUGIN_PATH}}"
export QML2_IMPORT_PATH="${PREFIX}/qml\${QML2_IMPORT_PATH:+:\${QML2_IMPORT_PATH}}"
# This Qt can't load the distribution's Fcitx plugin, built for its own Qt:
# when Fcitx is asked for, IBus's plugin, which Fcitx 5 also answers.
im="\${QT_IM_MODULES:-\${QT_IM_MODULE:-}}"
case ";\${im};" in
    *";ibus;"*) ;;
    *";fcitx"*) export QT_IM_MODULES="\${im};ibus" ;;
esac
exec "${PREFIX}/nectarlink-desktop" "\$@"
WRAPEOF
    chmod 0755 "${BIN_LINK}.new"
    mv -fT "${BIN_LINK}.new" "${BIN_LINK}"
else
    ln -sf "${PREFIX}/nectarlink-desktop" "${BIN_LINK}"
fi
rm -rf "${PREFIX}/.ready" "${PREFIX}/.old"
mv -T "${NEW}" "${PREFIX}/.ready"
sh "${PREFIX}/.ready/.finish"
if [[ "${EUID:-$(id -u)}" -eq 0 ]]; then
    install -m 0644 "${SELF_DIR}/share/applications/nectarlink.desktop" "${APPS_DIR}/nectarlink.desktop"
else
    # The desktop's PATH may leave out ~/.local/bin, so the entry names the
    # launcher in full, quoted and escaped as an Exec= line needs.
    exec_path="$(printf '%s' "${BIN_LINK}" | sed -e 's/[\\"`$]/\\&/g' -e 's/%/%%/g')"
    rm -f "${APPS_DIR}/nectarlink.desktop"
    while IFS= read -r line; do
        case "${line}" in
            "Exec=nectarlink-desktop"*) printf 'Exec="%s"%s\n' "${exec_path}" "${line#Exec=nectarlink-desktop}" ;;
            *) printf '%s\n' "${line}" ;;
        esac
    done < "${SELF_DIR}/share/applications/nectarlink.desktop" > "${APPS_DIR}/nectarlink.desktop"
    chmod 0644 "${APPS_DIR}/nectarlink.desktop"
fi
install -m 0644 "${SELF_DIR}/share/metainfo/org.nectarlink.desktop.metainfo.xml" "${META_DIR}/org.nectarlink.desktop.metainfo.xml"
# Every icon size, the scalable icon and the symbolic one, each in its folder.
(cd "${SELF_DIR}/share/icons/hicolor" && find . -type f -print) | while IFS= read -r icon; do
    install -Dm 0644 "${SELF_DIR}/share/icons/hicolor/${icon}" "${ICON_ROOT}/${icon}"
done
# The widget for KDE Plasma, without what an earlier version had in it.
rm -rf "${WIDGETS_DIR}/org.nectarlink.phone"
(cd "${SELF_DIR}/share/plasma/plasmoids" && find org.nectarlink.phone -type f -print) | while IFS= read -r file; do
    install -Dm 0644 "${SELF_DIR}/share/plasma/plasmoids/${file}" "${WIDGETS_DIR}/${file}"
done

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database -q "${APPS_DIR}" || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q -t -f "${ICON_ROOT}" || true
fi
# For everyone, it's root that installs: an update puts the firewall right too.
if [[ "${EUID:-$(id -u)}" -eq 0 ]]; then
    sh "${SELF_DIR}/open-firewall.sh" || true
fi
echo "Installed NectarLink to ${PREFIX} (${BIN_LINK})"
EOF
chmod 0755 "${BUNDLE_DIR}/install.sh"

cat > "${BUNDLE_DIR}/uninstall.sh" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail

# The app takes out what it put in the home folder itself (starting at login,
# the file managers' "Send to phone", phone apps in the menu), and quits.
if command -v nectarlink-desktop >/dev/null 2>&1; then
    timeout 30 nectarlink-desktop --uninstall </dev/null >/dev/null 2>&1 || true
elif [[ -x "${HOME}/.local/bin/nectarlink-desktop" ]]; then
    timeout 30 "${HOME}/.local/bin/nectarlink-desktop" --uninstall </dev/null >/dev/null 2>&1 || true
fi

if [[ "${EUID:-$(id -u)}" -eq 0 ]]; then
    rm -rf /opt/nectarlink
    rm -f /usr/local/bin/nectarlink-desktop
    rm -f /usr/share/applications/nectarlink.desktop
    rm -f /usr/share/metainfo/org.nectarlink.desktop.metainfo.xml
    rm -f /usr/share/icons/hicolor/*/apps/nectarlink.png /usr/share/icons/hicolor/scalable/apps/nectarlink.svg
    rm -f /usr/share/icons/hicolor/symbolic/apps/nectarlink-symbolic.svg
    ICON_ROOT="/usr/share/icons/hicolor"
    WIDGETS_DIR="/usr/share/plasma/plasmoids"
else
    PREFIX="${XDG_DATA_HOME:-$HOME/.local/share}/nectarlink-app"
    rm -rf "${PREFIX}"
    rm -f "${HOME}/.local/bin/nectarlink-desktop"
    rm -f "${XDG_DATA_HOME:-$HOME/.local/share}/applications/nectarlink.desktop"
    rm -f "${XDG_DATA_HOME:-$HOME/.local/share}/metainfo/org.nectarlink.desktop.metainfo.xml"
    ICON_ROOT="${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor"
    rm -f "${ICON_ROOT}"/*/apps/nectarlink.png "${ICON_ROOT}/scalable/apps/nectarlink.svg"
    rm -f "${ICON_ROOT}/symbolic/apps/nectarlink-symbolic.svg"
    WIDGETS_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/plasma/plasmoids"
fi
rm -rf "${WIDGETS_DIR}/org.nectarlink.phone"
# And the folders it was in, when nothing else is there.
rmdir "${WIDGETS_DIR}" "$(dirname "${WIDGETS_DIR}")" 2>/dev/null || true
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q -t -f "${ICON_ROOT}" >/dev/null 2>&1 || true
fi
echo "Uninstalled NectarLink."
EOF
chmod 0755 "${BUNDLE_DIR}/uninstall.sh"

OUT_DIR="${OUT_DIR:-${REPO_ROOT}/dist}"
mkdir -p "${OUT_DIR}"
OUT_TAR="${OUT_DIR}/${BUNDLE_NAME}.tar.gz"

# As root: the updater unpacks this as root, and tar then keeps the owner recorded.
# gzip -9 keeps the .tar.gz name the updater and install.sh look for.
tar --owner=0 --group=0 --numeric-owner -C "${STAGE_DIR}" -cf - "${BUNDLE_NAME}" | gzip -9 > "${OUT_TAR}"
echo "Built ${OUT_TAR}"
