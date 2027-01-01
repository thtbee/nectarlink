#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
#
# Installs NectarLink on Linux, with everything it needs, and shows each step
# as it goes:
#
#   curl -fsSL https://github.com/offhive/nectarlink/releases/latest/download/install.sh | sh
#
# It picks the package that fits this system (.deb with apt, .rpm with dnf
# or zypper, the tarball elsewhere), checks it against the release's
# SHA256SUMS.txt, installs it with its dependencies, and then sets up the
# parts that need administrator rights once: the phone as a webcam
# (v4l2loopback), the phone as a keyboard and mouse (/dev/uinput), and the
# firewall, for your local network only.
#
# Options, after `sh -s --` when piped:
#   --uninstall        Remove NectarLink and the system settings this added
#   --no-extras        Install the app only (no screen sharing, webcam or firewall setup)
#   --user             Install into your home folder, without administrator rights
#   --version X.Y.Z    Install that release instead of the latest
#   --package KIND     deb, rpm or tarball, instead of the one that fits
#   --help             Show this
#
# What GitHub doesn't give, it takes from the project's own address:
#
#   curl -fsSL https://downloads.nectarlink.org/install.sh | sh
#
# NECTARLINK_ASSETS_DIR=/path takes the release files from a folder instead
# of GitHub (for testing).

# Everything is in functions, called on the last line: piped into sh, the
# whole script has arrived before anything runs.

REPO="offhive/nectarlink"
# The second place, with the same files (.github/scripts/second-place.py).
SECOND="https://downloads.nectarlink.org"
DATA_PORT=7718
MDNS_PORT=5353
LOCALSEND_PORT=53317
MIN_GLIBC="2.39"
WEBCAM_NAME="NectarLink Webcam"
VCAM_MODULES_CONF="/etc/modules-load.d/nectarlink-vcam.conf"
VCAM_MODPROBE_CONF="/etc/modprobe.d/nectarlink-vcam.conf"
UINPUT_RULE="/etc/udev/rules.d/70-nectarlink-uinput.rules"
UINPUT_MODULES_CONF="/etc/modules-load.d/nectarlink-uinput.conf"
# The same rule as the .deb and .rpm bring it, from 0.1.8 on.
PACKAGED_UINPUT_RULE="/usr/lib/udev/rules.d/70-nectarlink-uinput.rules"
PRIVATE_NETS="192.168.0.0/16 10.0.0.0/8 172.16.0.0/12"

STEP=0
STEPS=8

setup_output() {
    if [ -t 1 ] && [ -z "${NO_COLOR:-}" ]; then
        BOLD="$(printf '\033[1m')"
        DIM="$(printf '\033[2m')"
        GREEN="$(printf '\033[32m')"
        YELLOW="$(printf '\033[33m')"
        RED="$(printf '\033[31m')"
        RESET="$(printf '\033[0m')"
    else
        BOLD="" DIM="" GREEN="" YELLOW="" RED="" RESET=""
    fi
}

step() {
    STEP=$((STEP + 1))
    printf '\n%s[%s/%s] %s%s\n' "$BOLD" "$STEP" "$STEPS" "$1" "$RESET"
}

say() { printf '      %s\n' "$1"; }
good() { printf '      %s%s%s\n' "$GREEN" "$1" "$RESET"; }
note() { printf '      %s%s%s\n' "$YELLOW" "$1" "$RESET"; }

fail() {
    printf '\n%sCould not %s NectarLink:%s %s\n' "$RED" "${FAIL_ACTION:-install}" "$RESET" "$1" >&2
    [ -n "${2:-}" ] && printf '%s\n' "$2" >&2
    exit 1
}

# Runs a command, showing it first, with its output indented beneath.
run() {
    printf '      %s$ %s%s\n' "$DIM" "$*" "$RESET"
    run_quietly "$@"
}

# `run` without showing the command.
run_quietly() {
    run_status=0
    # The status goes down the pipe on a line of its own, after the output.
    { "$@" </dev/null 2>&1 || run_status=$?; printf '\n__exit__ %s\n' "$run_status"; } | {
        while IFS= read -r line; do
            case "$line" in
                "__exit__ "*) exit "${line#__exit__ }" ;;
                "") ;;
                *) printf '        %s%s%s\n' "$DIM" "$line" "$RESET" ;;
            esac
        done
    }
}

# Writes the line $2 to the system file $1, showing both.
put_file() {
    printf '      %s$ write %s%s\n' "$DIM" "$1" "$RESET"
    printf '        %s%s%s\n' "$DIM" "$2" "$RESET"
    if [ -n "$SUDO" ]; then
        "$SUDO" mkdir -p "${1%/*}" && printf '%s\n' "$2" | "$SUDO" tee "$1" >/dev/null
    else
        mkdir -p "${1%/*}" && printf '%s\n' "$2" > "$1"
    fi
}

# `run` with administrator rights.
admin() {
    if [ -n "$SUDO" ]; then run "$SUDO" "$@"; else run "$@"; fi
}

# Runs the commands in $1, one a line, with administrator rights and stops at
# the first that fails. As text, never from a file: another program of this user
# could change that before it runs.
admin_commands() {
    printf '%s\n' "$1" | while IFS= read -r line; do
        printf '      %s$ %s%s\n' "$DIM" "$line" "$RESET"
    done
    if [ -n "$SUDO" ]; then run_quietly "$SUDO" sh -ec "$1"; else run_quietly sh -ec "$1"; fi
}

usage() {
    cat <<EOF
Installs NectarLink on Linux, with everything it needs.

  curl -fsSL https://github.com/$REPO/releases/latest/download/install.sh | sh
  curl -fsSL https://github.com/$REPO/releases/latest/download/install.sh | sh -s -- [options]

Options:
  --uninstall        Remove NectarLink and the system settings this added
  --no-extras        Install the app only (no screen sharing, webcam or firewall setup)
  --user             Install into your home folder, without administrator rights
  --version X.Y.Z    Install that release instead of the latest
  --package KIND     deb, rpm or tarball, instead of the one that fits
  --help             Show this
EOF
}

parse_args() {
    UNINSTALL=0
    EXTRAS=1
    USER_ONLY=0
    WANT_VERSION=""
    PACKAGE=""
    while [ $# -gt 0 ]; do
        case "$1" in
            --uninstall) UNINSTALL=1 ;;
            --no-extras) EXTRAS=0 ;;
            --user) USER_ONLY=1 ;;
            --version|--package)
                case "${2:-}" in
                    ""|-*) fail "$1 needs a value." ;;
                esac
                if [ "$1" = "--version" ]; then
                    WANT_VERSION="$2"
                else
                    PACKAGE="$2"
                fi
                shift
                ;;
            --version=|--package=) fail "${1%=} needs a value." ;;
            --version=*) WANT_VERSION="${1#--version=}" ;;
            --package=*) PACKAGE="${1#--package=}" ;;
            -h|--help) usage; exit 0 ;;
            *) fail "unknown option $1" "Run with --help to see the options." ;;
        esac
        shift
    done
    WANT_VERSION="${WANT_VERSION#v}"
    if [ -n "$WANT_VERSION" ] && ! printf '%s\n' "$WANT_VERSION" | grep -Eqx '[0-9]+\.[0-9]+\.[0-9]+(-nightly\.[0-9]+)?'; then
        fail "--version takes a release number, such as 0.1.7 or 0.1.7-nightly.11."
    fi
    case "$PACKAGE" in
        ""|deb|rpm|tarball) ;;
        *) fail "--package takes deb, rpm or tarball." ;;
    esac
    if [ "$USER_ONLY" -eq 1 ]; then
        case "$PACKAGE" in
            deb|rpm) fail "--user installs the tarball: a .$PACKAGE always goes to the whole computer." ;;
        esac
        [ "$(id -u)" -ne 0 ] || fail "--user installs for the user who runs it: run it without sudo."
    fi
}

# Whether version $1 is at least $2 (dotted numbers).
version_at_least() {
    [ "$(printf '%s\n%s\n' "$2" "$1" | sort -t. -k1,1n -k2,2n -k3,3n | head -n 1)" = "$2" ]
}

has() { command -v "$1" >/dev/null 2>&1; }

find_admin() {
    if [ "$(id -u)" -eq 0 ]; then
        SUDO=""
        HAVE_ADMIN=1
    elif has sudo; then
        SUDO="sudo"
        HAVE_ADMIN=1
    elif has doas; then
        SUDO="doas"
        HAVE_ADMIN=1
    else
        SUDO=""
        HAVE_ADMIN=0
    fi
}

# The user NectarLink runs as: whoever ran this, also through sudo.
find_user() {
    TARGET_USER="$(id -un)"
    TARGET_HOME="$HOME"
    if [ "$(id -u)" -eq 0 ] && [ -n "${SUDO_USER:-}" ] && [ "$SUDO_USER" != "root" ]; then
        TARGET_USER="$SUDO_USER"
        TARGET_HOME="$(getent passwd "$SUDO_USER" | cut -d: -f6)"
    fi
}

check_system() {
    step "Checking this computer"
    [ "$(uname -s)" = "Linux" ] || fail "this installer is for Linux." "On Windows, download the installer from https://github.com/$REPO/releases/latest"

    ARCH="$(uname -m)"
    case "$ARCH" in
        x86_64|amd64) ARCH="x86_64"; DEB_ARCH="amd64" ;;
        aarch64|arm64) ARCH="aarch64"; DEB_ARCH="arm64" ;;
        *) fail "NectarLink for Linux needs a 64-bit PC: Intel, AMD or ARM (this is $ARCH)." ;;
    esac
    # A 64-bit processor can run a 32-bit system (Raspberry Pi OS's 32-bit
    # edition, say), whose programs can't run the 64-bit app.
    if [ "$(getconf LONG_BIT 2>/dev/null)" = "32" ]; then
        fail "this is a 32-bit system, and NectarLink needs a 64-bit one." \
            "The processor is 64-bit ($ARCH): a 64-bit edition of the system runs NectarLink."
    fi

    OS_NAME="Linux"
    if [ -r /etc/os-release ]; then
        # shellcheck disable=SC1091
        OS_NAME="$(. /etc/os-release && printf '%s' "${PRETTY_NAME:-${NAME:-Linux}}")"
    fi

    # "glibc 2.39". Without awk, which a small openSUSE doesn't have.
    GLIBC="$(getconf GNU_LIBC_VERSION 2>/dev/null || true)"
    GLIBC="${GLIBC##* }"
    [ -n "$GLIBC" ] || fail "NectarLink needs glibc, and this system uses another C library (such as musl on Alpine)."
    version_at_least "$GLIBC" "$MIN_GLIBC" || fail "this system is too old for NectarLink (glibc $GLIBC; it needs $MIN_GLIBC or newer)." \
        "It runs on Ubuntu 24.04 or newer, Debian 13, Fedora 40 or newer, and other distributions from 2024 on."

    good "$OS_NAME, $ARCH, glibc $GLIBC"

    if [ -z "$PACKAGE" ]; then
        if has apt-get && has dpkg; then
            PACKAGE="deb"
        elif has dnf || has zypper; then
            PACKAGE="rpm"
        else
            PACKAGE="tarball"
        fi
    fi
    find_admin
    find_user
    if [ "$USER_ONLY" -eq 1 ]; then
        SUDO=""
        HAVE_ADMIN=0
    elif [ "$HAVE_ADMIN" -eq 1 ] && [ -n "$SUDO" ]; then
        say "Some steps need administrator rights; $SUDO may ask for your password."
        # Asked once, up front, rather than in the middle of a step. sudo
        # reads the password from the terminal, not from the piped script.
        if ! "$SUDO" true; then
            note "$SUDO didn't give administrator rights."
            SUDO=""
            HAVE_ADMIN=0
        fi
    fi
    if [ "$HAVE_ADMIN" -eq 0 ]; then
        # A second copy in the home folder would run beside that one, and only
        # one of them would be updated.
        if system_app_installed; then
            fail "it's already installed for the whole computer, and changing that needs administrator rights." \
                "Run this again with them, or remove that copy first."
        fi
        note "NectarLink goes into your home folder (~/.local/share/nectarlink-app), for you only."
        PACKAGE="tarball"
        if [ "$EXTRAS" -eq 1 ]; then
            note "Without administrator rights, the webcam, keyboard and firewall setup is skipped."
            EXTRAS=0
        fi
    fi
    case "$PACKAGE" in
        deb) say "Package: .deb, installed with apt" ;;
        rpm) if has dnf; then say "Package: .rpm, installed with dnf"; else say "Package: .rpm, installed with zypper"; fi ;;
        tarball) say "Package: the portable tarball" ;;
    esac
}

# Fetches $1 to file $2.
fetch() {
    if [ -n "${NECTARLINK_ASSETS_DIR:-}" ]; then
        cp "$NECTARLINK_ASSETS_DIR/${1##*/}" "$2"
    elif has curl; then
        # One that gives nothing for half a minute counts as not there.
        curl -fsSL --proto '=https' --tlsv1.2 --retry 2 --connect-timeout 15 --speed-limit 1000 --speed-time 30 -o "$2" "$1"
    elif has wget; then
        wget -q --https-only --tries=3 --timeout=30 -O "$2" "$1"
    else
        fail "this needs curl or wget to download NectarLink." "Install one of them and run this again."
    fi
}

# Fetches the release's file $1 from GitHub, or from the second place.
fetch_asset() {
    fetch "$BASE_URL/$1" "$WORK/$1" && return 0
    [ -z "${NECTARLINK_ASSETS_DIR:-}" ] || return 1
    say "GitHub didn't give $1. Trying $SECOND."
    fetch "$SECOND/v$VERSION/$1" "$WORK/$1"
}

find_release() {
    step "Finding the release"
    if [ -n "$WANT_VERSION" ]; then
        VERSION="$WANT_VERSION"
    elif [ -n "${NECTARLINK_ASSETS_DIR:-}" ]; then
        for f in "$NECTARLINK_ASSETS_DIR"/Nectarlink-*-linux-"$ARCH".tar.gz; do
            [ -f "$f" ] || continue
            VERSION="${f##*/Nectarlink-}"
            VERSION="${VERSION%-linux-"$ARCH".tar.gz}"
        done
    else
        VERSION=""
        if fetch "https://api.github.com/repos/$REPO/releases/latest" "$WORK/release.json"; then
            VERSION="$(sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"v\{0,1\}\([^"]*\)".*/\1/p' "$WORK/release.json" | head -n 1)"
        fi
        if [ -z "$VERSION" ]; then
            say "GitHub didn't say. Asking $SECOND."
            fetch "$SECOND/channels/stable.sig.json" "$WORK/stable.json" \
                || fail "couldn't reach GitHub or $SECOND to find the latest release." "Check the internet connection and try again."
            # The feed is JSON inside JSON, so its quotes have a backslash.
            VERSION="$(sed -n 's/.*\\"version\\"[[:space:]]*:[[:space:]]*\\"\([0-9.]*\)\\".*/\1/p' "$WORK/stable.json" | head -n 1)"
        fi
    fi
    [ -n "$VERSION" ] || fail "couldn't tell which version is the latest."
    BASE_URL="https://github.com/$REPO/releases/download/v$VERSION"
    case "$PACKAGE" in
        deb) ASSET="nectarlink_${VERSION}_${DEB_ARCH}.deb" ;;
        rpm) ASSET="nectarlink-${VERSION}-1.${ARCH}.rpm" ;;
        tarball) ASSET="Nectarlink-${VERSION}-linux-${ARCH}.tar.gz" ;;
    esac
    good "NectarLink $VERSION"
}

download() {
    step "Downloading $ASSET"
    say "From $BASE_URL"
    if [ "$ARCH" = "aarch64" ]; then
        # 64-bit ARM packages start with 0.1.7; an older release has none.
        hint="Releases before 0.1.7 have no packages for 64-bit ARM; leave out --version to get the latest."
    else
        hint="If this release has no such file yet, try --package tarball."
    fi
    fetch_asset "$ASSET" || fail "couldn't download $ASSET." "$hint"
    fetch_asset SHA256SUMS.txt || fail "couldn't download SHA256SUMS.txt to check the download."
    size="$(du -h "$WORK/$ASSET" | cut -f1)"
    say "Downloaded $size"
    expected="$(while read -r sum name; do
        case "$name" in "$ASSET" | "*$ASSET") printf '%s\n' "$sum" && break ;; esac
    done < "$WORK/SHA256SUMS.txt")"
    [ -n "$expected" ] || fail "$ASSET isn't listed in SHA256SUMS.txt, so it can't be checked."
    actual="$(sha256sum "$WORK/$ASSET" | cut -d' ' -f1)"
    [ "$actual" = "$expected" ] || fail "the download doesn't match SHA256SUMS.txt; it may be damaged." \
        "Nothing was installed. Try again in a moment."
    good "Checksum matches SHA256SUMS.txt"
    # Readable by the package manager's own user (apt's _apt).
    chmod 755 "$WORK"
    chmod 644 "$WORK/$ASSET"
}

install_tarball_dependencies() {
    # Qt's X11 plugin also needs xcb-util-cursor and its friends: without them
    # it can't load, and the app stops with "no Qt platform plugin" (#1595).
    missing="Some libraries didn't install; NectarLink may not start until they do."
    if has pacman; then
        admin pacman -S --needed --noconfirm libglvnd libx11 libxcb libxkbcommon wayland fontconfig freetype2 dbus \
            xcb-util-cursor xcb-util-wm xcb-util-image xcb-util-keysyms xcb-util-renderutil libxkbcommon-x11 libsm libice \
            fuse3 openh264 libpulse libxtst libxi libxrandr libxss wl-clipboard xclip xdg-utils polkit curl \
            || note "$missing"
    elif has apt-get; then
        admin apt-get install -y libxcb-cursor0 libxkbcommon-x11-0 libxcb-icccm4 libxcb-image0 libxcb-keysyms1 \
            libxcb-render-util0 libxcb-shape0 libxcb-xkb1 libsm6 libice6 || note "$missing"
    elif has dnf; then
        admin dnf install -y xcb-util-cursor xcb-util-wm xcb-util-image xcb-util-keysyms xcb-util-renderutil \
            libxkbcommon-x11 libSM libICE || note "$missing"
    elif has zypper; then
        admin zypper --non-interactive install libxcb-cursor0 libxkbcommon-x11-0 libxcb-icccm4 libxcb-image0 \
            libxcb-keysyms1 libxcb-render-util0 libSM6 libICE6 || note "$missing"
    else
        say "Make sure OpenGL, X11 or Wayland, fontconfig, freetype, D-Bus and xcb-util-cursor are installed."
    fi
}

# The checked file as the administrator installs it: a copy only root can
# change, checked again there, as the app's own updater does.
root_copy() {
    ROOT_DIR=""
    INSTALL_DIR="$WORK"
    [ -n "$SUDO" ] || return 0
    ROOT_DIR="/var/cache/nectarlink-install"
    # The shell that runs as root expands these.
    # shellcheck disable=SC2016
    "$SUDO" sh -ec '
        rm -rf -- "$3"
        mkdir -p -- "${3%/*}"
        mkdir -m 0755 -- "$3"
        cp -- "$1" "$3/"
        chmod 0644 "$3/${1##*/}"
        printf "%s  %s\n" "$2" "$3/${1##*/}" | sha256sum -c --status -
    ' sh "$WORK/$ASSET" "$expected" "$ROOT_DIR" </dev/null \
        || fail "the download changed after it was checked." "Nothing was installed. Try again in a moment."
    INSTALL_DIR="$ROOT_DIR"
}

remove_root_copy() {
    [ -z "${ROOT_DIR:-}" ] || "$SUDO" rm -rf -- "$ROOT_DIR" </dev/null || true
    ROOT_DIR=""
}

# With --version, an older release may take a newer one's place, which apt and
# zypper only do when told. dnf puts in the very version it's given.
install_app() {
    step "Installing NectarLink"
    root_copy
    case "$PACKAGE" in
        deb)
            admin env DEBIAN_FRONTEND=noninteractive apt-get update || note "Couldn't refresh the package lists; trying with what's there."
            admin env DEBIAN_FRONTEND=noninteractive apt-get install -y ${WANT_VERSION:+--allow-downgrades} "$INSTALL_DIR/$ASSET" \
                || fail "apt couldn't install the package." "The messages above say why."
            ;;
        rpm)
            if has dnf; then
                admin dnf install -y --nogpgcheck "$INSTALL_DIR/$ASSET" || fail "dnf couldn't install the package." "The messages above say why."
            else
                # Installed, and it asks for a restart (102, 103), skipped a repository it couldn't reach (106)
                # or a package's own script failed (107).
                admin zypper --non-interactive install --allow-unsigned-rpm ${WANT_VERSION:+--oldpackage} "$INSTALL_DIR/$ASSET" \
                    || case $? in
                        102 | 103 | 106 | 107) ;;
                        *) fail "zypper couldn't install the package." "The messages above say why." ;;
                    esac
            fi
            ;;
        tarball)
            admin tar -xzf "$INSTALL_DIR/$ASSET" -C "$INSTALL_DIR" || fail "couldn't unpack $ASSET."
            # Through bash, since /tmp may not allow running programs from it.
            if [ "$HAVE_ADMIN" -eq 1 ]; then
                install_tarball_dependencies
                admin bash "$INSTALL_DIR/Nectarlink-$VERSION-linux-$ARCH/install.sh" || fail "the tarball's installer failed." "The messages above say why."
            else
                run bash "$INSTALL_DIR/Nectarlink-$VERSION-linux-$ARCH/install.sh" || fail "the tarball's installer failed." "The messages above say why."
                case ":$PATH:" in
                    *":$HOME/.local/bin:"*) ;;
                    *) note "Add ~/.local/bin to your PATH to start it with nectarlink-desktop from a terminal." ;;
                esac
            fi
            ;;
    esac
    remove_root_copy
    good "NectarLink $VERSION is installed, with its entry in your app menu"
}

# Whether the kernel can load modules here (not in most containers).
can_load_modules() {
    [ -d "/lib/modules/$(uname -r)" ] && has modprobe
}

# The .deb and .rpm recommend these themselves; the tarball can't.
setup_screen() {
    step "This PC's screen on your other devices"
    if [ "$EXTRAS" -eq 0 ]; then say "Skipped."; return 0; fi
    if has gst-inspect-1.0 && gst-inspect-1.0 --exists pipewiresrc 2>/dev/null; then
        good "Ready"
        return 0
    fi
    if [ "$PACKAGE" != tarball ]; then
        : # Left out by this system's own settings.
    elif has pacman; then
        admin pacman -S --needed --noconfirm gstreamer gst-plugins-base gst-plugin-pipewire || true
    elif has apt-get; then
        admin env DEBIAN_FRONTEND=noninteractive apt-get install -y gstreamer1.0-tools gstreamer1.0-plugins-base \
            gstreamer1.0-pipewire || true
    elif has dnf; then
        admin dnf install -y gstreamer1 gstreamer1-plugins-base pipewire-gstreamer || true
    elif has zypper; then
        admin zypper --non-interactive install gstreamer-utils gstreamer-plugins-base gstreamer-plugin-pipewire || true
    fi
    if has gst-inspect-1.0 && gst-inspect-1.0 --exists pipewiresrc 2>/dev/null; then
        good "Ready"
    else
        note "On Wayland, showing this PC's screen needs GStreamer's PipeWire plugin, which isn't installed."
    fi
}

setup_webcam() {
    step "Phone as webcam"
    if [ "$EXTRAS" -eq 0 ]; then say "Skipped."; return 0; fi
    if ! can_load_modules; then
        note "Skipped: this system can't load kernel modules (a container?)."
        return 0
    fi
    if ! modinfo v4l2loopback >/dev/null 2>&1; then
        say "Installing the v4l2loopback driver, which gives apps the NectarLink Webcam"
        if has apt-get; then
            admin env DEBIAN_FRONTEND=noninteractive apt-get install -y "linux-headers-$(uname -r)" \
                || note "No kernel headers for $(uname -r); the driver may not build."
            admin env DEBIAN_FRONTEND=noninteractive apt-get install -y v4l2loopback-dkms || true
        elif has dnf; then
            admin dnf install -y v4l2loopback || true
        elif has zypper; then
            admin zypper --non-interactive install v4l2loopback-kmp-default || true
        elif has pacman; then
            admin pacman -S --needed --noconfirm v4l2loopback-dkms || true
        fi
    fi
    if ! modinfo v4l2loopback >/dev/null 2>&1; then
        if has dnf; then
            note "Fedora gets v4l2loopback from RPM Fusion. To use the phone as a webcam, enable it"
            note "(https://rpmfusion.org/Configuration), then run: sudo dnf install v4l2loopback"
        else
            note "v4l2loopback isn't available for this kernel; the phone as webcam won't work until it is."
        fi
        return 0
    fi
    put_file "$VCAM_MODULES_CONF" "v4l2loopback"
    put_file "$VCAM_MODPROBE_CONF" "options v4l2loopback exclusive_caps=1 card_label=\"$WEBCAM_NAME\""
    if [ -d /sys/module/v4l2loopback ]; then
        good "Ready: the driver is loaded and starts with the computer"
        return 0
    fi
    if admin modprobe v4l2loopback exclusive_caps=1 "card_label=$WEBCAM_NAME"; then
        good "Ready: apps list the NectarLink Webcam"
    elif has mokutil && mokutil --sb-state 2>/dev/null | grep -q enabled; then
        note "Secure Boot blocks the new driver until its key is enrolled. Run:"
        note "  sudo mokutil --import /var/lib/dkms/mok.pub"
        note "then restart and choose Enroll MOK. After that, the webcam works."
    else
        note "The driver didn't load now; it will after a restart."
    fi
}

setup_input() {
    step "Phone as keyboard and mouse"
    if [ -e "$PACKAGED_UINPUT_RULE" ]; then
        good "Ready: the package lets your phone type and move the pointer here"
        return 0
    fi
    if [ "$EXTRAS" -eq 0 ]; then say "Skipped."; return 0; fi
    if [ ! -d /etc/udev ]; then
        note "Skipped: this system has no udev."
        return 0
    fi
    # The signed-in user (not every account) may create input devices, as
    # with game controller drivers.
    put_file "$UINPUT_RULE" 'KERNEL=="uinput", SUBSYSTEM=="misc", TAG+="uaccess", OPTIONS+="static_node=uinput"'
    put_file "$UINPUT_MODULES_CONF" "uinput"
    if can_load_modules; then
        admin modprobe uinput || true
    fi
    if has udevadm && [ -d /run/udev ]; then
        admin udevadm control --reload-rules || true
        admin udevadm trigger --sysname-match=uinput || true
    fi
    good "Ready: your phone can type and move the pointer here"
}

# The numbers in the text $1, one a line and each once.
numbers() {
    printf '%s\n' "$1" | tr -cs '0-9' '\n' | grep -v '^0*$' | sort -un
}

# Where the app of the user this is for keeps its data.
app_data() {
    printf '%s' "${XDG_DATA_HOME:-$TARGET_HOME/.local/share}/Nectarlink"
}

# The text of file $1, also when only root can read it.
read_file() {
    cat "$1" 2>/dev/null </dev/null || { [ -n "$SUDO" ] && "$SUDO" cat "$1" 2>/dev/null </dev/null; } || true
}

# Sets OPEN_PORTS, and IPV6_PORTS for the ones only used over IPv6: what the app
# and `nectarlink daemon` really use. Each keeps the port it had ("<port>
# [<its IPv6 port>]" in its data folder), and one that never ran starts with
# DATA_PORT.
find_ports() {
    data="$(app_data)"
    OPEN_PORTS="$LOCALSEND_PORT"
    IPV6_PORTS=""
    app_ports="$(read_file "$data/port")"
    for saved in "${app_ports:-$DATA_PORT}" "$(read_file "$data/node/port")" "$(read_file /var/lib/nectarlink/port)"; do
        main="${saved%% *}"
        OPEN_PORTS="$OPEN_PORTS $main"
        [ "$main" = "$saved" ] || IPV6_PORTS="$IPV6_PORTS ${saved#* }"
    done
    # A port set by hand in the daemon's settings.
    for settings in "${XDG_CONFIG_HOME:-$TARGET_HOME/.config}/nectarlink/node.toml" /etc/nectarlink/node.toml; do
        OPEN_PORTS="$OPEN_PORTS $(read_file "$settings" | sed -n 's/^[[:space:]]*port[[:space:]]*=[[:space:]]*\([0-9][0-9]*\).*/\1/p')"
    done
    # Only numbers from here on: these become commands root runs.
    OPEN_PORTS="$(numbers "$OPEN_PORTS")"
    IPV6_PORTS="$(numbers "$IPV6_PORTS")"
}

# The ports to open to the network $1.
ports_for() {
    case "$1" in
        fe80::*) numbers "$OPEN_PORTS $IPV6_PORTS" ;;
        *) numbers "$OPEN_PORTS" ;;
    esac
}

# Prints the commands that open (with $1 = prepend) or close (delete) the ports.
# In front of the rules that are there: the first that fits decides, and that
# may be one that denies.
ufw_rules() {
    for net in $PRIVATE_NETS fe80::/10; do
        for port in $(ports_for "$net"); do
            echo "ufw $1 allow from $net to any port $port proto tcp"
            echo "ufw $1 allow from $net to any port $port proto udp"
        done
        echo "ufw $1 allow from $net to any port $MDNS_PORT proto udp"
    done
}

# The commands for firewalld, in each of $ZONES.
firewalld_rules() {
    for zone in $ZONES; do
        for net in $PRIVATE_NETS fe80::/10; do
            # IPv6 rules are refused where IPv6 is off, and then nothing comes in that way.
            case "$net" in fe80::*) family=ipv6 may_fail=" || true" ;; *) family=ipv4 may_fail="" ;; esac
            for port in $(ports_for "$net"); do
                for proto in tcp udp; do
                    echo "firewall-cmd --permanent --zone=$zone --$1-rich-rule='rule family=\"$family\" source address=\"$net\" port port=\"$port\" protocol=\"$proto\" accept'$may_fail"
                done
            done
            echo "firewall-cmd --permanent --zone=$zone --$1-rich-rule='rule family=\"$family\" source address=\"$net\" port port=\"$MDNS_PORT\" protocol=\"udp\" accept'$may_fail"
        done
    done
}

# Adds the firewalld zone $1 to ZONES, once.
add_zone() {
    case "$1" in "" | *[!A-Za-z0-9_-]*) return 0 ;; esac
    case " $ZONES " in *" $1 "*) ;; *) ZONES="$ZONES $1" ;; esac
}

# Sets ZONES to the ones of the networks this computer is on: a rule in another
# zone lets nobody in.
find_zones() {
    ZONES=""
    default_zone="$(firewall-cmd --get-default-zone 2>/dev/null </dev/null)"
    for dev in $(ip -o route show default 2>/dev/null </dev/null | sed -n 's/.* dev \([^ ]*\).*/\1/p' | sort -u); do
        zone="$(firewall-cmd --get-zone-of-interface="$dev" 2>/dev/null </dev/null)" || zone=""
        add_zone "${zone:-$default_zone}"
    done
    [ -n "$ZONES" ] || add_zone "$default_zone"
}

# Sets ZONES to the ones with a rule for one of $OPEN_PORTS.
find_opened_zones() {
    ZONES=""
    any_port="$(printf '%s' "$OPEN_PORTS" | tr '\n' '|')"
    for zone in $($SUDO firewall-cmd --permanent --get-zones 2>/dev/null </dev/null); do
        if $SUDO firewall-cmd --permanent --zone="$zone" --list-rich-rules 2>/dev/null </dev/null \
            | grep -Eq "port=\"($any_port)\""; then
            add_zone "$zone"
        fi
    done
}

firewall_kind() {
    if has ufw && $SUDO ufw status 2>/dev/null </dev/null | grep -q '^Status: active'; then
        echo ufw
    elif has firewall-cmd && firewall-cmd --state >/dev/null 2>&1 </dev/null; then
        echo firewalld
    fi
}

# Tells the app which ports were opened (it can't read the rules itself). Ones
# noted before stay, on lines of their own, for the uninstaller to close. With
# $1 = opening, before the first rule, all of them are such: if a step fails,
# some may be open.
remember_firewall() {
    [ -n "$TARGET_HOME" ] || return 0
    dir="$(app_data)"
    opened="$(numbers "$OPEN_PORTS $IPV6_PORTS")"
    noted_before="$(read_file "$dir/firewall_verified")"
    if [ "$1" = opening ]; then
        noted_before="$noted_before $opened"
        opened=""
    fi
    noted="$opened"
    for port in $(numbers "$noted_before"); do
        printf '%s\n' "$opened" | grep -qx "$port" || noted="${noted:+$noted
}earlier $port"
    done
    if [ "$(id -u)" -eq 0 ] && [ "$TARGET_USER" != "root" ]; then
        # The user's shell expands these, so a quote in the folder name stays a quote.
        # shellcheck disable=SC2016
        NL_DIR="$dir" NL_NOTED="$noted" su -s /bin/sh "$TARGET_USER" \
            -c 'mkdir -p "$NL_DIR" && printf "%s\n" "$NL_NOTED" > "$NL_DIR/firewall_verified"' 2>/dev/null || true
    elif mkdir -p "$dir"; then
        printf '%s\n' "$noted" > "$dir/firewall_verified" || true
    fi
}

setup_firewall() {
    step "Firewall"
    if [ "$EXTRAS" -eq 0 ]; then say "Skipped."; return 0; fi
    find_ports
    case "$(firewall_kind)" in
        ufw)
            say "Opening NectarLink's ports to your local network only"
            remember_firewall opening
            ufw_rules prepend | while IFS= read -r rule; do
                # IPv6 rules fail where ufw has IPv6 turned off; that's fine.
                # shellcheck disable=SC2086
                admin $rule || case "$rule" in *fe80::*) ;; *) exit 1 ;; esac
            done || { note "Some rules didn't apply; NectarLink's Settings can fix this later."; return 0; }
            remember_firewall opened
            good "Ready: phones on your network can reach this PC"
            ;;
        firewalld)
            say "Opening NectarLink's ports to your local network only"
            find_zones
            remember_firewall opening
            # For good, and in the running firewall: reloading it would drop what
            # other programs (Docker, say) added since it started.
            admin_commands "$(firewalld_rules add; firewalld_rules add | sed 's/ --permanent//')" || { note "Some rules didn't apply; NectarLink's Settings can fix this later."; return 0; }
            remember_firewall opened
            good "Ready: phones on your network can reach this PC"
            ;;
        *)
            good "No firewall is on, so there's nothing to open"
            ;;
    esac
}

finish() {
    printf '\n%sNectarLink %s is ready.%s\n' "$BOLD" "$VERSION" "$RESET"
    echo "Open it from your app menu, or run nectarlink-desktop. Then install the"
    echo "Android app and pair: https://github.com/$REPO#get-started"
    echo "It checks for updates itself and asks before installing one. If it was"
    echo "already open, quit and open it again."
}

# Whether the .deb is installed. dpkg still knows a package that was removed
# but not purged, and `dpkg -s` succeeds for that one too.
deb_installed() {
    has dpkg-query || return 1
    # shellcheck disable=SC2016  # dpkg-query expands it
    case "$(dpkg-query -W -f='${Status}' nectarlink 2>/dev/null)" in
        *" installed") return 0 ;;
    esac
    return 1
}

# Whether NectarLink itself is installed outside the home folder.
system_app_installed() {
    deb_installed \
        || { has rpm && rpm -q --quiet nectarlink 2>/dev/null; } \
        || [ -d /opt/nectarlink ]
}

# Whether this script's files in /etc are there.
system_settings_present() {
    [ -e "$VCAM_MODULES_CONF" ] || [ -e "$VCAM_MODPROBE_CONF" ] || [ -e "$UINPUT_RULE" ] || [ -e "$UINPUT_MODULES_CONF" ]
}

# Takes the block the app adds for starting at login out of the config file
# $1, whose comments start with $2. A file whose markers don't pair up, one
# begin line then one end line, is left alone, as the app leaves it: what lies
# between could be the user's own.
remove_login_block() {
    [ -f "$1" ] || return 0
    grep -qF "NectarLink at login" "$1" 2>/dev/null || return 0
    block_status=0
    awk -v begin="$2 >>> NectarLink at login (managed by NectarLink: Settings > General; turning it off removes it) >>>" \
        -v end="$2 <<< NectarLink at login <<<" '
        function trim(s) { sub(/^[ \t\r]+/, "", s); sub(/[ \t\r]+$/, "", s); return s }
        NR == FNR {
            t = trim($0)
            blank[FNR] = (t == "")
            if (t == begin) { begins++; first = FNR } else if (t == end) { ends++; last = FNR }
            next
        }
        FNR == 1 {
            if (begins == 0 && ends == 0) exit 4
            if (begins != 1 || ends != 1 || first > last) exit 3
            # The blank line put before the block goes with it.
            if (first > 1 && blank[first - 1]) first--
        }
        FNR < first || FNR > last
    ' "$1" "$1" > "$WORK/login-block" || block_status=$?
    case "$block_status" in
        # Written through any link, keeping the file and its permissions.
        0) cat "$WORK/login-block" > "$1" && say "Removed starting at login from $1" ;;
        4) ;;
        *) note "Left $1 as it is: its NectarLink at login lines are incomplete. Remove them by hand." ;;
    esac
}

# Has the app take out what it put in the home folder itself: the "Send to
# phone" entries of the file managers, phone apps in the menu, its place in
# their sidebars. A running copy quits. While its files are still there.
remove_user_entries() {
    has nectarlink-desktop || [ -x "$TARGET_HOME/.local/bin/nectarlink-desktop" ] || return 0
    # The user's shell expands these.
    # shellcheck disable=SC2016
    entries='PATH="$PATH:$HOME/.local/bin"; exec timeout 30 nectarlink-desktop --uninstall'
    say "Removing its entries from your menus and file manager"
    if [ "$(id -u)" -eq 0 ] && [ "$TARGET_USER" != "root" ]; then
        su -s /bin/sh "$TARGET_USER" -c "$entries" </dev/null >/dev/null 2>&1 || true
    else
        sh -c "$entries" </dev/null >/dev/null 2>&1 || true
    fi
}

# The ways the app starts at login on window managers: a systemd user unit,
# and a block in each compositor's config. The autostart entry goes with the
# menu entry above.
remove_login_ways() {
    login_config="${XDG_CONFIG_HOME:-$TARGET_HOME/.config}"
    login_units="$login_config/systemd/user"
    if [ -e "$login_units/nectarlink-autostart.service" ] \
        || [ -L "$login_units/graphical-session.target.wants/nectarlink-autostart.service" ]; then
        run rm -f "$login_units/nectarlink-autostart.service" \
            "$login_units/graphical-session.target.wants/nectarlink-autostart.service"
        # Root's own user manager isn't the one that had it.
        if [ "$(id -u)" -ne 0 ] && has systemctl; then
            systemctl --user daemon-reload >/dev/null 2>&1 || true
        fi
    fi
    for login_file in hypr/hyprland.conf sway/config i3/config labwc/autostart bspwm/bspwmrc river/init; do
        remove_login_block "$login_config/$login_file" "#"
    done
    remove_login_block "$TARGET_HOME/.sway/config" "#"
    remove_login_block "$TARGET_HOME/.i3/config" "#"
    remove_login_block "$login_config/niri/config.kdl" "//"
}

uninstall() {
    STEPS=3
    FAIL_ACTION="remove"
    find_admin
    find_user
    step "Removing NectarLink"
    user_share="${XDG_DATA_HOME:-$TARGET_HOME/.local/share}"
    # This script or the app opened the firewall.
    firewall_opened=0
    [ -e "$user_share/Nectarlink/firewall_verified" ] && firewall_opened=1
    # Every port they noted. The note of a version up to 0.1.7 can miss the
    # installer's own two.
    IPV6_PORTS=""
    OPEN_PORTS="$(numbers "$DATA_PORT $LOCALSEND_PORT $(read_file "$user_share/Nectarlink/firewall_verified")")"
    # Administrator rights only for what's outside the home folder: a copy
    # installed there comes off without them. Asked once, up front, as when
    # installing.
    if [ -n "$SUDO" ]; then
        if system_app_installed; then
            say "Removing it needs administrator rights; $SUDO may ask for your password."
            "$SUDO" true || fail "it's installed for the whole computer, which needs administrator rights."
        elif system_settings_present || [ "$firewall_opened" -eq 1 ]; then
            say "Removing its system settings needs administrator rights; $SUDO may ask for your password."
            "$SUDO" true || { note "Without administrator rights, the system settings stay."; SUDO=""; HAVE_ADMIN=0; }
        else
            SUDO=""
            HAVE_ADMIN=0
        fi
    fi
    remove_user_entries
    removed=0
    if deb_installed; then
        admin env DEBIAN_FRONTEND=noninteractive apt-get remove -y nectarlink && removed=1
    fi
    if has rpm && rpm -q --quiet nectarlink 2>/dev/null; then
        if has dnf; then admin dnf remove -y nectarlink && removed=1
        elif has zypper; then admin zypper --non-interactive remove nectarlink && removed=1
        else admin rpm -e nectarlink && removed=1
        fi
    fi
    if [ -d /opt/nectarlink ]; then
        admin rm -rf /opt/nectarlink /usr/local/bin/nectarlink-desktop /usr/share/applications/nectarlink.desktop \
            /usr/share/metainfo/org.nectarlink.desktop.metainfo.xml /usr/share/icons/hicolor/scalable/apps/nectarlink.svg \
            /usr/share/icons/hicolor/*/apps/nectarlink.png \
            /usr/share/icons/hicolor/symbolic/apps/nectarlink-symbolic.svg \
            /usr/share/plasma/plasmoids/org.nectarlink.phone && removed=1
        # The folders the widget was in, when Plasma isn't here.
        [ ! -d /usr/share/plasma/plasmoids ] \
            || admin rmdir --ignore-fail-on-non-empty /usr/share/plasma/plasmoids /usr/share/plasma || true
    fi
    if [ -d "$user_share/nectarlink-app" ]; then
        run rm -rf "$user_share/nectarlink-app" "$TARGET_HOME/.local/bin/nectarlink-desktop" \
            "$user_share/metainfo/org.nectarlink.desktop.metainfo.xml" \
            "$user_share/plasma/plasmoids/org.nectarlink.phone" && removed=1
        [ ! -d "$user_share/plasma/plasmoids" ] \
            || run rmdir --ignore-fail-on-non-empty "$user_share/plasma/plasmoids" "$user_share/plasma" || true
    fi
    # The menu entry and icon the app keeps for itself, and starting with the computer.
    run rm -f "$user_share/applications/nectarlink.desktop" "$user_share/applications/"nectarlink-app-*.desktop \
        "$user_share/icons/hicolor/"*/apps/nectarlink.png \
        "$user_share/icons/hicolor/scalable/apps/nectarlink.svg" \
        "$user_share/icons/hicolor/symbolic/apps/nectarlink-symbolic.svg" \
        "$user_share/icons/hicolor/scalable/apps/nectarlink-symbolic.svg" \
        "${XDG_CONFIG_HOME:-$TARGET_HOME/.config}/autostart/nectarlink.desktop" \
        "${XDG_CONFIG_HOME:-$TARGET_HOME/.config}/nectarlink/starts-at-login"
    remove_login_ways
    if [ "$removed" -eq 1 ]; then good "The app is removed"; else say "The app wasn't installed by a package or the tarball."; fi

    step "Removing the system settings"
    if [ "$HAVE_ADMIN" -eq 1 ]; then
        admin rm -f "$VCAM_MODULES_CONF" "$VCAM_MODPROBE_CONF" "$UINPUT_RULE" "$UINPUT_MODULES_CONF"
        if has udevadm && [ -d /run/udev ]; then admin udevadm control --reload-rules || true; fi
        good "Webcam and keyboard settings are removed"
    elif system_settings_present; then
        note "Without administrator rights, settings in /etc stay."
    else
        say "There are none to remove."
    fi

    step "Closing the firewall"
    if [ "$HAVE_ADMIN" -eq 0 ] && [ "$firewall_opened" -eq 0 ]; then
        say "NectarLink's ports weren't opened."
    elif [ "$HAVE_ADMIN" -eq 0 ]; then
        note "Without administrator rights, NectarLink's ports stay open."
    else
        case "$(firewall_kind)" in
            ufw)
                ufw_rules delete | while IFS= read -r rule; do
                    # shellcheck disable=SC2086
                    admin $rule || true
                done
                good "NectarLink's ports are closed again"
                ;;
            firewalld)
                find_opened_zones
                admin_commands "$(firewalld_rules remove | sed 's/$/ || true/'
                    firewalld_rules remove | sed -e 's/ --permanent//' -e 's/$/ || true/')" || true
                good "NectarLink's ports are closed again"
                ;;
            *) say "No firewall is on." ;;
        esac
    fi

    printf '\n%sNectarLink is removed.%s\n' "$BOLD" "$RESET"
    echo "Your settings and paired devices are still in ${user_share}/Nectarlink;"
    echo "delete that folder to remove them too."
}

main() {
    # modprobe, modinfo and udevadm live in sbin, which isn't always on a user's PATH.
    PATH="$PATH:/usr/sbin:/sbin"
    setup_output
    parse_args "$@"
    WORK="$(mktemp -d "${TMPDIR:-/tmp}/nectarlink-install.XXXXXX")" || fail "couldn't create a temporary folder."
    trap 'remove_root_copy; rm -rf "$WORK"' EXIT
    trap 'exit 130' INT TERM

    if [ "$UNINSTALL" -eq 1 ]; then
        printf '%sNectarLink uninstaller%s\n' "$BOLD" "$RESET"
        uninstall
        return 0
    fi

    printf '%sNectarLink installer%s\n' "$BOLD" "$RESET"
    check_system
    find_release
    download
    install_app
    setup_screen
    setup_webcam
    setup_input
    setup_firewall
    finish
}

main "$@"
