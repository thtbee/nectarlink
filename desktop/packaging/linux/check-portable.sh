#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
# Checks the portable download opens on a system that has only what install.sh
# installs for it: each in a clean container of its own, never one the .deb was
# in, whose dependencies would hide a missing one (#1595, #1741). There it's
# installed as a user does, every library is looked up, and the app opens its
# window on two virtual displays, X11 and Wayland, and must quit without QML
# warnings. Whether there really was a window is asked of the displays.
#
#   check-portable.sh DIST    the folder with Nectarlink-*-linux-*.tar.gz
#
# The displays run outside the containers: installing them in one would bring
# libraries along. Needs docker (or podman: DOCKER=podman), Xvfb, xwininfo
# (x11-utils), sway and jq.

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
    local opened session page data code display
    for opened in x11:home x11:settings wayland:home wayland:settings; do
        session="${opened%:*}" page="${opened#*:}"
        echo "Opening the window: ${session}, ${page}"
        # Only the one display, so it can't end up on the other.
        display="XDG_SESSION_TYPE=x11 DISPLAY='${X11_DISPLAY}'"
        [[ "${session}" == x11 ]] || display="XDG_SESSION_TYPE=wayland WAYLAND_DISPLAY='${SWAY_DISPLAY}'"
        data="/home/user/check-${session}-${page}"
        mkdir "${data}"
        printf '%s\n' '{ "walkthroughCompleted": true }' > "${data}/desktop-settings.json"
        chown -R user: "${data}"
        code=0
        # Qt draws without a graphics driver, which the container doesn't have.
        su user -c "${display} QT_QUICK_BACKEND=software NECTARLINK_NO_ADB=1 \
            NECTARLINK_UI_CHECK_PAGE='${page#home}' \
            timeout -k 10 120 nectarlink-desktop --ui-check --data-dir '${data}'" > /tmp/check.log 2>&1 || code=$?
        cat /tmp/check.log
        if [[ "${code}" -ne 0 ]]; then
            echo "error: the app didn't open its window and quit cleanly (${session}, ${page}, exit code ${code})" >&2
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
PIDS=()
trap '[[ "${#PIDS[@]}" -eq 0 ]] || kill "${PIDS[@]}" 2>/dev/null || true; rm -rf "${WORK}"' EXIT

mkdir "${WORK}/assets"
cp "${DIST}"/Nectarlink-*-linux-"$(uname -m)".tar.gz "${SCRIPT_DIR}/install.sh" "${WORK}/assets/"
(cd "${WORK}/assets" && sha256sum ./*.tar.gz | sed 's| \./| |' > SHA256SUMS.txt)
chmod -R a+rX "${WORK}"

# It picks a free number and says which. Without access control: only this
# machine reaches it.
Xvfb -displayfd 3 -screen 0 1600x1000x24 -ac -nolisten tcp 3> "${WORK}/display" 2> "${WORK}/xvfb.log" &
PIDS+=($!)

# A Wayland desktop without a screen or a graphics driver.
mkdir -m 700 "${WORK}/run"
export SWAYSOCK="${WORK}/run/sway.sock"
printf '%s\n' 'xwayland disable' 'output * resolution 1600x1000' > "${WORK}/sway.conf"
env -u DISPLAY -u WAYLAND_DISPLAY XDG_RUNTIME_DIR="${WORK}/run" WLR_BACKENDS=headless WLR_RENDERER=pixman \
    WLR_LIBINPUT_NO_DEVICES=1 sway -c "${WORK}/sway.conf" > "${WORK}/sway.log" 2>&1 &
PIDS+=($!)

sway_display() {
    find "${WORK}/run" -name 'wayland-*' ! -name '*.lock' -printf '%f\n' | head -n 1
}
for _ in {1..100}; do
    [[ ! -s "${WORK}/display" || -z "$(sway_display)" || ! -S "${SWAYSOCK}" ]] || break
    sleep 0.1
done
if [[ ! -s "${WORK}/display" || -z "$(sway_display)" || ! -S "${SWAYSOCK}" ]]; then
    cat "${WORK}/xvfb.log" "${WORK}/sway.log" >&2
    echo "error: a virtual display didn't start" >&2
    exit 1
fi
X11_DISPLAY=":$(cat "${WORK}/display")"

# Whether a window of the app's size shows on the display. Nothing else opens one there.
window_on_x11() {
    local id
    for id in $(xwininfo -display "${X11_DISPLAY}" -root -children 2>/dev/null | awk '$1 ~ /^0x/ { print $1 }'); do
        if xwininfo -display "${X11_DISPLAY}" -id "${id}" 2>/dev/null \
            | awk '/^ *Width:/ { width = $2 } /Map State: IsViewable/ && width >= 400 { found = 1 } END { exit !found }'; then
            return 0
        fi
    done
    return 1
}
window_on_wayland() {
    swaymsg -t get_tree 2>/dev/null \
        | jq -e '[.. | objects | select(.app_id? and .visible == true and .rect.width >= 400)] | length > 0' >/dev/null
}
# Notes the displays a window was seen on, until it's stopped.
watch_for_windows() {
    while true; do
        ! window_on_x11 || touch "${WORK}/seen-x11"
        ! window_on_wayland || touch "${WORK}/seen-wayland"
        sleep 0.5
    done
}

images=(docker.io/library/ubuntu:24.04)
# Arch has no image for 64-bit ARM.
[[ "$(uname -m)" != x86_64 ]] || images+=(docker.io/library/archlinux:latest)
for image in "${images[@]}"; do
    echo "--- ${image}"
    rm -f "${WORK}/seen-x11" "${WORK}/seen-wayland"
    watch_for_windows &
    watcher=$!
    PIDS+=("${watcher}")
    "${DOCKER}" run --rm --ipc=host -e X11_DISPLAY="${X11_DISPLAY}" -e DISPLAY_UID="$(id -u)" \
        -e SWAY_DISPLAY="/wayland/$(sway_display)" -v "${WORK}/run:/wayland" \
        -v /tmp/.X11-unix:/tmp/.X11-unix -v "${WORK}/assets:/assets:ro" -v "${SCRIPT_DIR}:/scripts:ro" \
        "${image}" bash /scripts/check-portable.sh --inside
    kill "${watcher}"
    for session in x11 wayland; do
        if [[ ! -e "${WORK}/seen-${session}" ]]; then
            cat "${WORK}/sway.log" >&2
            echo "error: the app ran, but no window showed on ${session}" >&2
            exit 1
        fi
    done
done
echo "The portable download opens on each, on X11 and on Wayland"
