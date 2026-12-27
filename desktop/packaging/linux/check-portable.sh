#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
# Checks the portable download opens on a system that has only what install.sh
# installs for it: each in a clean container of its own, never one the .deb was
# in, whose dependencies would hide a missing one (#1595, #1741). There it's
# installed as a user does, every library is looked up, and the app opens its
# window on a virtual display and must quit without QML warnings.
#
#   check-portable.sh DIST    the folder with Nectarlink-*-linux-*.tar.gz
#
# The display runs outside the containers: installing it in one would bring
# libraries along. Needs docker (or podman: DOCKER=podman) and Xvfb.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

# What every Ubuntu desktop has and a bare container doesn't: the .deb's
# dependencies (build-deb.sh) without the ones install.sh adds for the
# portable download, and without those only they bring (libxcb-util1).
UBUNTU_DESKTOP=(
    libstdc++6 zlib1g libzstd1 libbrotli1 libglib2.0-0t64 libgssapi-krb5-2 libdbus-1-3
    libfontconfig1 libfreetype6 libgl1 libegl1 libxkbcommon0 libx11-6 libx11-xcb1 libxcb1
    libxcb-glx0 libxcb-randr0 libxcb-render0 libxcb-shm0 libxcb-sync1 libxcb-xfixes0
    libwayland-client0 libwayland-cursor0 libwayland-egl1
)

inside() {
    if command -v pacman >/dev/null; then
        # install.sh lists all it needs here.
        pacman -Syu --noconfirm >/dev/null
    else
        apt-get update -qq
        DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends "${UBUNTU_DESKTOP[@]}" >/dev/null
    fi
    NECTARLINK_ASSETS_DIR=/assets sh /assets/install.sh --package tarball --no-extras 2>&1 | tee /tmp/install.log
    if grep -F "Some libraries didn't install" /tmp/install.log; then
        echo "error: install.sh couldn't install what the app needs" >&2
        exit 1
    fi
    bash /scripts/check-libraries.sh /opt/nectarlink

    # With the ID of the user outside, whose display it is (Ubuntu has one with 1000 already).
    useradd -m -o -u "${DISPLAY_UID}" user
    local page data code
    for page in home settings; do
        echo "Opening the window: ${page}"
        data="/home/user/check-${page}"
        mkdir "${data}"
        printf '%s\n' '{ "walkthroughCompleted": true }' > "${data}/desktop-settings.json"
        chown -R user: "${data}"
        code=0
        # Qt draws without a graphics driver, which the container doesn't have.
        su user -c "DISPLAY='${DISPLAY}' QT_QUICK_BACKEND=software NECTARLINK_NO_ADB=1 \
            NECTARLINK_UI_CHECK_PAGE='${page#home}' \
            timeout -k 10 120 nectarlink-desktop --ui-check --data-dir '${data}'" > /tmp/check.log 2>&1 || code=$?
        cat /tmp/check.log
        if [[ "${code}" -ne 0 ]]; then
            echo "error: the app didn't open its window and quit cleanly (${page}, exit code ${code})" >&2
            exit 1
        fi
        # It opened one, rather than ended early for another reason.
        grep -qF -e '--ui-check: no QML warnings' /tmp/check.log
    done
}

if [[ "${1:-}" == --inside ]]; then
    inside
    exit 0
fi

DIST="$(cd "${1:?usage: check-portable.sh DIST}" && pwd)"
DOCKER="${DOCKER:-docker}"
WORK="$(mktemp -d -t nectarlink-check-portable-XXXXXX)"
XVFB_PID=""
trap '[[ -z "${XVFB_PID}" ]] || kill "${XVFB_PID}" 2>/dev/null || true; rm -rf "${WORK}"' EXIT

mkdir "${WORK}/assets"
cp "${DIST}"/Nectarlink-*-linux-"$(uname -m)".tar.gz "${SCRIPT_DIR}/install.sh" "${WORK}/assets/"
(cd "${WORK}/assets" && sha256sum ./*.tar.gz | sed 's| \./| |' > SHA256SUMS.txt)
chmod -R a+rX "${WORK}"

# It picks a free number and says which. Without access control: only this
# machine reaches it.
Xvfb -displayfd 3 -screen 0 1600x1000x24 -ac -nolisten tcp 3> "${WORK}/display" 2> "${WORK}/xvfb.log" &
XVFB_PID=$!
for _ in {1..100}; do
    [[ ! -s "${WORK}/display" ]] || break
    sleep 0.1
done
if [[ ! -s "${WORK}/display" ]]; then
    cat "${WORK}/xvfb.log" >&2
    echo "error: the virtual display didn't start" >&2
    exit 1
fi

images=(docker.io/library/ubuntu:24.04)
# Arch has no image for 64-bit ARM.
[[ "$(uname -m)" != x86_64 ]] || images+=(docker.io/library/archlinux:latest)
for image in "${images[@]}"; do
    echo "--- ${image}"
    "${DOCKER}" run --rm --ipc=host -e DISPLAY=":$(cat "${WORK}/display")" -e DISPLAY_UID="$(id -u)" \
        -v /tmp/.X11-unix:/tmp/.X11-unix -v "${WORK}/assets:/assets:ro" -v "${SCRIPT_DIR}:/scripts:ro" \
        "${image}" bash /scripts/check-portable.sh --inside
done
echo "The portable download opens on each"
