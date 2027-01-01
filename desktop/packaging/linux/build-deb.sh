#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
# Builds a Debian/Ubuntu .deb package for NectarLink Desktop:
#   dist/nectarlink_<version>_<arch>.deb

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/../../.." && pwd)"
DESKTOP_DIR="${REPO_ROOT}/desktop/app"

VERSION="${VERSION:-$(awk -F'"' '/^version[[:space:]]*=[[:space:]]*"/ { print $2; exit }' "${REPO_ROOT}/Cargo.toml")}"
if [[ -z "${VERSION}" ]]; then
    echo "error: could not determine version from ${REPO_ROOT}/Cargo.toml" >&2
    exit 1
fi
# Inside the package a nightly is 1.2.3~nightly.N: `~` sorts before the
# release, as `-` does in our versions, so apt and dnf take the release over
# its nightlies. File names keep the `-`.
PKG_VERSION="$(printf '%s' "${VERSION}" | sed 's/-/~/')"

ARCH="${ARCH:-$(dpkg --print-architecture 2>/dev/null || uname -m)}"
case "${ARCH}" in
    x86_64|amd64) DEB_ARCH="amd64" ;;
    aarch64|arm64) DEB_ARCH="arm64" ;;
    *) DEB_ARCH="${ARCH}" ;;
esac

# Locate Qt 6 qmake if available so we can bundle a private Qt 6.12+ runtime
# when built against a non-system Qt SDK (e.g. aqtinstall on Ubuntu 24.04).
# Qt's folder for this architecture, as aqtinstall names it.
case "${DEB_ARCH}" in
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
    (cd "${REPO_ROOT}" && cargo build --release -p nectarlink-desktop -p nectarlink-mcp -p nectarlink-cli)
fi

STAGE_DIR="$(mktemp -d -t nectarlink-deb-XXXXXX)"
trap 'rm -rf "${STAGE_DIR}"' EXIT

bash "${SCRIPT_DIR}/build-translations.sh" "${STAGE_DIR}/translations"

PKG_ROOT="${STAGE_DIR}/nectarlink_${VERSION}_${DEB_ARCH}"
mkdir -p \
    "${PKG_ROOT}/DEBIAN" \
    "${PKG_ROOT}/usr/bin" \
    "${PKG_ROOT}/usr/lib/nectarlink" \
    "${PKG_ROOT}/usr/share/nectarlink" \
    "${PKG_ROOT}/usr/share/applications" \
    "${PKG_ROOT}/usr/share/metainfo"

install -m 0755 "${BIN_PATH}" "${PKG_ROOT}/usr/lib/nectarlink/nectarlink-desktop"
# What AI agents run (Settings > AI agents), next to the app so its setup lines find it.
AGENT_PATH="${AGENT_PATH:-$(dirname "${BIN_PATH}")/nectarlink-agent}"
[[ ! -f "${AGENT_PATH}" ]] || install -m 0755 "${AGENT_PATH}" "${PKG_ROOT}/usr/lib/nectarlink/nectarlink-agent"
# The command-line client, which also runs NectarLink on a computer without a
# screen (`nectarlink daemon`, #731), and its systemd units (not enabled).
CLI_PATH="${CLI_PATH:-$(dirname "${BIN_PATH}")/nectarlink}"
if [[ -f "${CLI_PATH}" ]]; then
    install -m 0755 "${CLI_PATH}" "${PKG_ROOT}/usr/bin/nectarlink"
    install -Dm 0644 "${SCRIPT_DIR}/nectarlink-node.service" "${PKG_ROOT}/usr/lib/systemd/user/nectarlink-node.service"
    install -Dm 0644 "${SCRIPT_DIR}/nectarlink-node.system.service" "${PKG_ROOT}/usr/lib/systemd/system/nectarlink-node.service"
    install -Dm 0644 "${SCRIPT_DIR}/node.toml.example" "${PKG_ROOT}/usr/share/doc/nectarlink/node.toml.example"
fi
for adapter in "$(dirname "${BIN_PATH}")"/libnectarlink-video-ffmpeg*.so; do
    [[ ! -f "${adapter}" ]] || install -m 0755 "${adapter}" "${PKG_ROOT}/usr/lib/nectarlink/"
done
install -m 0755 "${SCRIPT_DIR}/open-firewall.sh" "${PKG_ROOT}/usr/lib/nectarlink/open-firewall.sh"
# The phone as touchpad, keyboard, gamepad and pen needs /dev/uinput.
install -Dm 0644 "${SCRIPT_DIR}/70-nectarlink-uinput.rules" "${PKG_ROOT}/usr/lib/udev/rules.d/70-nectarlink-uinput.rules"
mkdir -p "${PKG_ROOT}/usr/lib/modules-load.d"
echo uinput > "${PKG_ROOT}/usr/lib/modules-load.d/nectarlink-uinput.conf"
chmod 0644 "${PKG_ROOT}/usr/lib/modules-load.d/nectarlink-uinput.conf"
cat > "${PKG_ROOT}/usr/bin/nectarlink-desktop" <<'EOF'
#!/usr/bin/env sh
if [ -d /usr/lib/nectarlink/lib ]; then
    export LD_LIBRARY_PATH="/usr/lib/nectarlink/lib${LD_LIBRARY_PATH:+:${LD_LIBRARY_PATH}}"
    export QT_PLUGIN_PATH="/usr/lib/nectarlink/plugins${QT_PLUGIN_PATH:+:${QT_PLUGIN_PATH}}"
    export QML2_IMPORT_PATH="/usr/lib/nectarlink/qml${QML2_IMPORT_PATH:+:${QML2_IMPORT_PATH}}"
    # This Qt can't load the distribution's Fcitx plugin, built for its own
    # Qt: when Fcitx is asked for, IBus's plugin, which Fcitx 5 also answers.
    im="${QT_IM_MODULES:-${QT_IM_MODULE:-}}"
    case ";${im};" in
        *";ibus;"*) ;;
        *";fcitx"*) export QT_IM_MODULES="${im};ibus" ;;
    esac
fi
exec /usr/lib/nectarlink/nectarlink-desktop "$@"
EOF
chmod 0755 "${PKG_ROOT}/usr/bin/nectarlink-desktop"

for qm in "${STAGE_DIR}"/translations/nectarlink_*.qm; do
    if [[ -f "${qm}" ]]; then
        install -m 0644 "${qm}" "${PKG_ROOT}/usr/share/nectarlink/$(basename "${qm}")"
    fi
done

install -m 0644 "${SCRIPT_DIR}/nectarlink.desktop" "${PKG_ROOT}/usr/share/applications/nectarlink.desktop"
install -m 0644 "${SCRIPT_DIR}/org.nectarlink.desktop.metainfo.xml" "${PKG_ROOT}/usr/share/metainfo/org.nectarlink.desktop.metainfo.xml"

bash "${SCRIPT_DIR}/install-icons.sh" "${PKG_ROOT}/usr/share/icons/hicolor"
bash "${SCRIPT_DIR}/install-plasma-widget.sh" "${PKG_ROOT}/usr/share"

QT_DEPENDS=""
# The Qt install a private copy came from and where it went, for the notices.
QT_NOTICES=()
bundle_private_qt_if_needed() {
    local qmake_bin="${QMAKE:-}"
    if [[ -z "${qmake_bin}" || ! -x "${qmake_bin}" ]]; then
        QT_DEPENDS=", libqt6core6t64 | libqt6core6, libqt6gui6, libqt6widgets6, libqt6qml6, libqt6quick6, libqt6network6, libqt6opengl6, libqt6dbus6, libqt6svg6, qml6-module-qtquick, qml6-module-qtquick-window, qml6-module-qtquick-controls, qml6-module-qtquick-layouts, qml6-module-qtqml-workerscript"
        return 0
    fi
    local qt_libs
    qt_libs="$("${qmake_bin}" -query QT_INSTALL_LIBS 2>/dev/null || true)"
    if [[ -z "${qt_libs}" || "${qt_libs}" == /usr/* ]]; then
        QT_DEPENDS=", libqt6core6t64 | libqt6core6, libqt6gui6, libqt6widgets6, libqt6qml6, libqt6quick6, libqt6network6, libqt6opengl6, libqt6dbus6, libqt6svg6, qml6-module-qtquick, qml6-module-qtquick-window, qml6-module-qtquick-controls, qml6-module-qtquick-layouts, qml6-module-qtqml-workerscript"
        return 0
    fi

    echo "Bundling private Qt runtime from ${qt_libs} into /usr/lib/nectarlink..."
    local dest="${PKG_ROOT}/usr/lib/nectarlink"
    mkdir -p "${dest}/lib" "${dest}/plugins" "${dest}/qml"

    # Only what the app loads (qt-bundle.sh lists it).
    bash "${SCRIPT_DIR}/qt-bundle.sh" "${qmake_bin}" "${dest}/lib" "${dest}/plugins" "${dest}/qml"
    QT_NOTICES=("$("${qmake_bin}" -query QT_INSTALL_PREFIX)" "${dest}")

    cat > "${dest}/qt.conf" <<'QTEOF'
[Paths]
Prefix = .
Libraries = lib
Plugins = plugins
Qml2Imports = qml
QTEOF
}

bundle_private_qt_if_needed
bash "${SCRIPT_DIR}/write-notices.sh" "${PKG_ROOT}/usr/share/doc/nectarlink" "${DEB_ARCH}" "${QT_NOTICES[@]}"

# What the app and a bundled Qt load from the system: Qt itself needs EGL,
# GLib and Kerberos (Qt Network), its X11 plugin the xcb libraries (and on
# arm64 libSM and libICE), its
# Wayland plugin the Wayland ones. CI installs the .deb in a clean Ubuntu and
# checks the bundled libraries and these plugins find everything.
BASE_DEPENDS="libc6, libgcc-s1, libstdc++6, zlib1g, libzstd1, libbrotli1, libglib2.0-0t64 | libglib2.0-0, libgssapi-krb5-2, libdbus-1-3, libfontconfig1, libfreetype6, libgl1, libegl1, libxkbcommon0, libxkbcommon-x11-0, libx11-6, libx11-xcb1, libxcb1, libxcb-cursor0, libxcb-glx0, libxcb-icccm4, libxcb-image0, libxcb-keysyms1, libxcb-randr0, libxcb-render0, libxcb-render-util0, libxcb-shape0, libxcb-shm0, libxcb-sync1, libxcb-util1, libxcb-xfixes0, libxcb-xkb1, libsm6, libice6, libwayland-client0, libwayland-cursor0, libwayland-egl1"
if [[ -n "${QT_DEPENDS}" ]]; then
    # The system's Qt packages bring their own.
    BASE_DEPENDS="libc6, libgcc-s1, libstdc++6, libgl1, libx11-6, libxcb1, libxkbcommon0, libwayland-client0, libfontconfig1, libfreetype6, libdbus-1-3"
fi

INSTALLED_SIZE="$(du -sk "${PKG_ROOT}/usr" | awk '{print $1}')"

cat > "${PKG_ROOT}/DEBIAN/control" <<EOF
Package: nectarlink
Version: ${PKG_VERSION}
Section: net
Priority: optional
Architecture: ${DEB_ARCH}
Installed-Size: ${INSTALLED_SIZE}
Depends: ${BASE_DEPENDS}${QT_DEPENDS}
Recommends: fuse3, curl | wget, libavcodec63 | libavcodec62 | libavcodec61 | libavcodec60, libopenh264-8 | libopenh264-7 | libopenh264-6, gstreamer1.0-tools, gstreamer1.0-pipewire, gstreamer1.0-plugins-base, pulseaudio-utils, pipewire-bin, libxtst6, libxi6, libxrandr2, libxss1, wl-clipboard, xclip, xdg-utils, bluez, pkexec | policykit-1
Suggests: v4l2loopback-dkms, ffmpeg, network-manager
Maintainer: thtbee <302257494+thtbee@users.noreply.github.com>
Homepage: https://github.com/offhive/nectarlink
Description: Connect your Android phone and Linux PC over LAN
 NectarLink links your Android phone and Linux desktop over your local
 network with end-to-end encryption, clipboard sync, notification
 mirroring, file transfer, screen/camera/audio streaming, and SMS/calls.
EOF

cat > "${PKG_ROOT}/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e
# An update: $2 is the version before.
if [ "$1" = configure ] && [ -n "$2" ]; then
    sh /usr/lib/nectarlink/open-firewall.sh || true
fi
# The rule for /dev/uinput counts now, not only after a restart.
if command -v udevadm >/dev/null 2>&1 && [ -d /run/udev ]; then
    modprobe -q uinput 2>/dev/null || true
    udevadm control --reload-rules || true
    udevadm trigger --sysname-match=uinput || true
fi
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database -q /usr/share/applications || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor || true
fi
exit 0
EOF
chmod 0755 "${PKG_ROOT}/DEBIAN/postinst"

cat > "${PKG_ROOT}/DEBIAN/postrm" <<'EOF'
#!/bin/sh
set -e
if [ "$1" = remove ] && command -v udevadm >/dev/null 2>&1 && [ -d /run/udev ]; then
    udevadm control --reload-rules || true
fi
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database -q /usr/share/applications || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor || true
fi
exit 0
EOF
chmod 0755 "${PKG_ROOT}/DEBIAN/postrm"

OUT_DIR="${OUT_DIR:-${REPO_ROOT}/dist}"
mkdir -p "${OUT_DIR}"
OUT_DEB="${OUT_DIR}/nectarlink_${VERSION}_${DEB_ARCH}.deb"

# xz -9 is smaller than Ubuntu's zstd default, and every dpkg reads it
# (since 1.15.6), as do tools that unpack the .deb without dpkg.
dpkg-deb --root-owner-group -Zxz -z9 --build "${PKG_ROOT}" "${OUT_DEB}"
echo "Built ${OUT_DEB}"
