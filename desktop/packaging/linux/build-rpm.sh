#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
# Builds a Fedora/openSUSE .rpm package for NectarLink Desktop from the .deb
# that build-deb.sh made, so both install exactly the same files:
#   dist/nectarlink-<version>-1.<arch>.rpm
# Needs rpmbuild (the `rpm` package on Debian and Ubuntu) and dpkg-deb.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/../../.." && pwd)"

VERSION="${VERSION:-$(awk -F'"' '/^version[[:space:]]*=[[:space:]]*"/ { print $2; exit }' "${REPO_ROOT}/Cargo.toml")}"
if [[ -z "${VERSION}" ]]; then
    echo "error: could not determine version from ${REPO_ROOT}/Cargo.toml" >&2
    exit 1
fi
# Inside the package a nightly is 1.2.3~nightly.N: `~` sorts before the
# release, as `-` does in our versions, so apt and dnf take the release over
# its nightlies. File names keep the `-`.
PKG_VERSION="$(printf '%s' "${VERSION}" | sed 's/-/~/')"

ARCH="${ARCH:-$(uname -m)}"
case "${ARCH}" in
    x86_64|amd64) RPM_ARCH="x86_64"; DEB_ARCH="amd64"; LIB_SUFFIX="()(64bit)" ;;
    aarch64|arm64) RPM_ARCH="aarch64"; DEB_ARCH="arm64"; LIB_SUFFIX="()(64bit)" ;;
    *) echo "error: unsupported architecture ${ARCH}" >&2; exit 1 ;;
esac

OUT_DIR="${OUT_DIR:-${REPO_ROOT}/dist}"
DEB="${DEB:-${OUT_DIR}/nectarlink_${VERSION}_${DEB_ARCH}.deb}"
if [[ ! -f "${DEB}" ]]; then
    echo "error: ${DEB} not found; run build-deb.sh first" >&2
    exit 1
fi

STAGE_DIR="$(mktemp -d -t nectarlink-rpm-XXXXXX)"
trap 'rm -rf "${STAGE_DIR}"' EXIT
TREE="${STAGE_DIR}/tree"
mkdir -p "${TREE}" "${STAGE_DIR}/rpmbuild"/{BUILD,RPMS,SOURCES,SPECS,SRPMS,BUILDROOT}
dpkg-deb -x "${DEB}" "${TREE}"

# What the program and its bundled libraries need from the system, as
# shared-library names any RPM distribution resolves, minus the ones that
# ship inside the package. Plus the newest glibc symbol version used.
mapfile -t ELF_FILES < <(find "${TREE}" -type f -exec sh -c 'head -c 4 "$1" | grep -q "ELF"' sh {} \; -print)
declare -A BUNDLED=()
for f in "${ELF_FILES[@]}"; do
    BUNDLED["$(basename "${f}")"]=1
    soname="$(readelf -d "${f}" 2>/dev/null | sed -n 's/.*(SONAME).*\[\(.*\)\]/\1/p')"
    [[ -n "${soname}" ]] && BUNDLED["${soname}"]=1
done
declare -A NEEDED=()
for f in "${ELF_FILES[@]}"; do
    # Optional, loaded only when what they need is there: the FFmpeg video
    # adapters (one per libavcodec version) and Qt's GTK theme.
    case "${f}" in
        */libnectarlink-video-ffmpeg*|*/platformthemes/*) continue ;;
    esac
    while read -r lib; do
        [[ -n "${lib}" && -z "${BUNDLED[${lib}]:-}" ]] && NEEDED["${lib}"]=1
    done < <(readelf -d "${f}" 2>/dev/null | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p')
done
GLIBC="$(objdump -T "${TREE}/usr/lib/nectarlink/nectarlink-desktop" | grep -o 'GLIBC_[0-9.]*' | sort -V | tail -n 1)"
REQUIRES=""
for lib in $(printf '%s\n' "${!NEEDED[@]}" | sort); do
    # The loader is required through libc itself.
    [[ "${lib}" == ld-linux* ]] && continue
    # Qt ships inside the package; a Qt library it doesn't bundle is only
    # linked by the QML plugin of a module the app doesn't import.
    [[ "${lib}" == libQt6* ]] && continue
    REQUIRES+="Requires: ${lib}${LIB_SUFFIX}"$'\n'
done
if [[ -n "${GLIBC}" ]]; then
    REQUIRES+="Requires: libc.so.6(${GLIBC})(64bit)"$'\n'
fi

# The command-line client and the headless node's systemd units (#731), when
# the .deb carries them (build-deb.sh adds them once the CLI is built).
CLI_FILES=""
if [[ -f "${TREE}/usr/bin/nectarlink" ]]; then
    CLI_FILES="/usr/bin/nectarlink
/usr/lib/systemd/user/nectarlink-node.service
/usr/lib/systemd/system/nectarlink-node.service"
fi

cat > "${STAGE_DIR}/rpmbuild/SPECS/nectarlink.spec" <<EOF
Name:           nectarlink
Version:        ${PKG_VERSION}
Release:        1
Summary:        Connect your Android phone and Linux PC over LAN
License:        GPL-3.0-or-later
URL:            https://github.com/offhive/nectarlink
BuildArch:      ${RPM_ARCH}
AutoReqProv:    no
${REQUIRES}
Recommends:     polkit
Recommends:     curl
Recommends:     xdg-utils
Recommends:     wl-clipboard
Recommends:     xclip
Recommends:     libXtst
Recommends:     libXi.so.6${LIB_SUFFIX}
Recommends:     libXrandr.so.2${LIB_SUFFIX}
Recommends:     libXss.so.1${LIB_SUFFIX}
Recommends:     pulseaudio-utils
Recommends:     pipewire-utils
Recommends:     pipewire-gstreamer
Recommends:     gstreamer1-plugins-base
Recommends:     libavcodec-free
Recommends:     openh264
Recommends:     bluez
Recommends:     fuse3
Suggests:       v4l2loopback
Suggests:       ffmpeg-free
Suggests:       NetworkManager

# Bundled Qt libraries are shipped as built: no stripping, debug packages
# or build-id links.
%global debug_package %{nil}
%global __os_install_post %{nil}
%global _build_id_links none

%description
NectarLink links your Android phone and Linux desktop over your local
network with end-to-end encryption: clipboard sync, notification
mirroring, file transfer, screen, camera and audio streaming, and texts
and calls.

%install
cp -a "${TREE}/usr" "%{buildroot}/"

%files
/usr/bin/nectarlink-desktop
/usr/lib/nectarlink
/usr/share/nectarlink
/usr/share/doc/nectarlink
/usr/share/applications/nectarlink.desktop
/usr/share/metainfo/org.nectarlink.desktop.metainfo.xml
/usr/share/icons/hicolor/*/apps/nectarlink.*
/usr/share/icons/hicolor/symbolic/apps/nectarlink-symbolic.svg
# Without Plasma the folders above the widget are only ours, and go with it.
%dir /usr/share/plasma
%dir /usr/share/plasma/plasmoids
/usr/share/plasma/plasmoids/org.nectarlink.phone
/usr/lib/udev/rules.d/70-nectarlink-uinput.rules
/usr/lib/modules-load.d/nectarlink-uinput.conf
${CLI_FILES}

%post
if [ "\$1" -ge 2 ]; then sh /usr/lib/nectarlink/open-firewall.sh || :; fi
# The rule for /dev/uinput counts now, not only after a restart.
if [ -d /run/udev ]; then
    modprobe -q uinput >/dev/null 2>&1 || :
    udevadm control --reload-rules >/dev/null 2>&1 || :
    udevadm trigger --sysname-match=uinput >/dev/null 2>&1 || :
fi
update-desktop-database -q /usr/share/applications >/dev/null 2>&1 || :
gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor >/dev/null 2>&1 || :

%postun
if [ "\$1" -eq 0 ] && [ -d /run/udev ]; then udevadm control --reload-rules >/dev/null 2>&1 || :; fi
update-desktop-database -q /usr/share/applications >/dev/null 2>&1 || :
gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor >/dev/null 2>&1 || :
EOF

# Its own database: a Debian or Ubuntu host has no system one. The payload
# is xz -9 rather than this host's gzip default: a third smaller, and every
# rpm on the distributions we support reads it.
rpmbuild -bb --quiet \
    --define "_topdir ${STAGE_DIR}/rpmbuild" \
    --define "_dbpath ${STAGE_DIR}/rpmdb" \
    --define "_binary_payload w9.xzdio" \
    --define "_rpmfilename %%{NAME}-%%{VERSION}-%%{RELEASE}.%%{ARCH}.rpm" \
    "${STAGE_DIR}/rpmbuild/SPECS/nectarlink.spec"

mkdir -p "${OUT_DIR}"
OUT_RPM="${OUT_DIR}/nectarlink-${VERSION}-1.${RPM_ARCH}.rpm"
cp "${STAGE_DIR}/rpmbuild/RPMS/nectarlink-${PKG_VERSION}-1.${RPM_ARCH}.rpm" "${OUT_RPM}"
echo "Built ${OUT_RPM}"
