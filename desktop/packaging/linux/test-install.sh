#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
# Tests install.sh and the package scripts without building the app: makes
# the .deb, .rpm and tarball around a stand-in program (/bin/true), then has
# install.sh install and remove them in clean containers, as root on Ubuntu
# 24.04, Fedora 40 and Arch, and as a user without sudo; then once more as if
# on 64-bit ARM, where it must take the aarch64 files.
#
# Needs dpkg-deb, rpmbuild, readelf, Qt lrelease, Python 3 and docker
# (or podman: DOCKER=podman).

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DOCKER="${DOCKER:-docker}"
WORK="$(mktemp -d -t nectarlink-test-install-XXXXXX)"
trap 'rm -rf "${WORK}"' EXIT
DIST="${WORK}/dist"
mkdir -p "${DIST}" "${WORK}/qt"/{lib,plugins,qml}

# A private Qt that's empty, so the packages need no Qt from the system.
cp /bin/true "${WORK}/nectarlink-desktop"
# The CLI beside it, which build-deb.sh packages with the node's units (#731).
cp /bin/true "${WORK}/nectarlink"
printf '%s\n' 'stale catalogue' > "${WORK}/nectarlink_xx.qm"
cat > "${WORK}/qmake" <<EOF
#!/bin/sh
case "\$2" in
    QT_INSTALL_PREFIX) echo "${WORK}/qt" ;;
    QT_INSTALL_LIBS) echo "${WORK}/qt/lib" ;;
    QT_INSTALL_PLUGINS) echo "${WORK}/qt/plugins" ;;
    QT_INSTALL_QML) echo "${WORK}/qt/qml" ;;
esac
EOF
chmod +x "${WORK}/qmake"
# The QML modules and single plugins the packages copy (qt-bundle.sh), as
# stand-ins, and notices written beforehand, so no Rust build is needed.
while IFS= read -r module; do
    mkdir -p "${WORK}/qt/qml/${module}"
    printf 'module %s\n' "${module//\//.}" > "${WORK}/qt/qml/${module}/qmldir"
done < <(bash "${SCRIPT_DIR}/qt-bundle.sh" --qml-modules)
mapfile -t PLUGIN_FILES < <(bash "${SCRIPT_DIR}/qt-bundle.sh" --plugin-files)
for plugin in "${PLUGIN_FILES[@]}"; do
    mkdir -p "$(dirname "${WORK}/qt/plugins/${plugin}")"
    printf '%s\n' 'stand-in plugin' > "${WORK}/qt/plugins/${plugin}"
done
# Of the image formats and icon engines, all but SVG as a picture format.
mkdir -p "${WORK}/qt/plugins/imageformats" "${WORK}/qt/plugins/iconengines"
for plugin in imageformats/libqjpeg.so imageformats/libqsvg.so iconengines/libqsvgicon.so; do
    printf '%s\n' 'stand-in plugin' > "${WORK}/qt/plugins/${plugin}"
done
# LayerShellQt, where build-layer-shell-qt.sh puts it.
LAYER_SHELL_FILES=(lib/libLayerShellQtInterface.so.6 plugins/wayland-shell-integration/liblayer-shell.so)
mkdir -p "${WORK}/qt/plugins/wayland-shell-integration"
for file in "${LAYER_SHELL_FILES[@]}"; do
    printf '%s\n' 'stand-in library' > "${WORK}/qt/${file}"
done
IBUS_PLUGIN=plugins/platforminputcontexts/libibusplatforminputcontextplugin.so
printf '%s\n' 'stand-in notices' > "${WORK}/notices.txt"

export BIN_PATH="${WORK}/nectarlink-desktop" QMAKE="${WORK}/qmake" OUT_DIR="${DIST}" VERSION=9.9.9
export NOTICES="${WORK}/notices.txt"
"${SCRIPT_DIR}/build-deb.sh" >/dev/null
"${SCRIPT_DIR}/build-rpm.sh" >/dev/null
"${SCRIPT_DIR}/build-tarball.sh" >/dev/null
# A clean build must generate and ship Brazilian Portuguese, rather than
# depend on .qm files left over from a previous release build.
dpkg-deb -x "${DIST}/nectarlink_9.9.9_$(dpkg --print-architecture).deb" "${WORK}/deb-content"
test -s "${WORK}/deb-content/usr/share/nectarlink/nectarlink_pt_BR.qm"
test ! -e "${WORK}/deb-content/usr/share/nectarlink/nectarlink_xx.qm"
# The license and notices, and the QML modules qt-bundle.sh lists.
test -s "${WORK}/deb-content/usr/share/doc/nectarlink/LICENSE"
test -s "${WORK}/deb-content/usr/share/doc/nectarlink/THIRD-PARTY-NOTICES.txt"
test -f "${WORK}/deb-content/usr/lib/nectarlink/qml/QtQuick/Controls/Basic/qmldir"
# Typing through IBus and Fcitx 5, and compose keys: Qt's input method plugins.
test -s "${WORK}/deb-content/usr/lib/nectarlink/${IBUS_PLUGIN}"
for plugin in "${PLUGIN_FILES[@]}"; do
    test -s "${WORK}/deb-content/usr/lib/nectarlink/plugins/${plugin}"
done
test -s "${WORK}/deb-content/usr/lib/nectarlink/plugins/imageformats/libqjpeg.so"
test -s "${WORK}/deb-content/usr/lib/nectarlink/plugins/iconengines/libqsvgicon.so"
test ! -e "${WORK}/deb-content/usr/lib/nectarlink/plugins/imageformats/libqsvg.so"
rpm -qlp "${DIST}/nectarlink-9.9.9-1.$(uname -m).rpm" > "${WORK}/rpm-content"
grep -qx /usr/share/doc/nectarlink/THIRD-PARTY-NOTICES.txt "${WORK}/rpm-content"
grep -qx "/usr/lib/nectarlink/${IBUS_PLUGIN}" "${WORK}/rpm-content"
for file in "${LAYER_SHELL_FILES[@]}"; do
    test -s "${WORK}/deb-content/usr/lib/nectarlink/${file}"
    grep -qx "/usr/lib/nectarlink/${file}" "${WORK}/rpm-content"
done
# The CLI and the headless node's units, in both packages (#731).
for f in /usr/bin/nectarlink /usr/lib/systemd/user/nectarlink-node.service /usr/lib/systemd/system/nectarlink-node.service; do
    test -f "${WORK}/deb-content${f}"
    grep -qx "${f}" "${WORK}/rpm-content"
done
# The widget for KDE Plasma, in all three, and all of it, in every language.
WIDGET=share/plasma/plasmoids/org.nectarlink.phone
{
    (cd "${SCRIPT_DIR}/../../plasma/package" && find . -type f)
    for po in "${SCRIPT_DIR}"/../../plasma/po/*.po; do
        echo "./contents/locale/$(basename "${po}" .po)/LC_MESSAGES/plasma_applet_org.nectarlink.phone.mo"
    done
} | sort > "${WORK}/widget-files"
grep -qF ./contents/locale/pt_BR/ "${WORK}/widget-files"
(cd "${WORK}/deb-content/usr/${WIDGET}" && find . -type f | sort) | diff "${WORK}/widget-files" -
sed -n "s|^/usr/${WIDGET}/\(.*\..*\)\$|./\1|p" "${WORK}/rpm-content" | sort | diff "${WORK}/widget-files" -
# The rule that lets the phone type and point, in both, and the same as install.sh writes for the tarball.
for f in /usr/lib/udev/rules.d/70-nectarlink-uinput.rules /usr/lib/modules-load.d/nectarlink-uinput.conf; do
    test -s "${WORK}/deb-content${f}"
    grep -qx "${f}" "${WORK}/rpm-content"
done
grep -qF "'$(grep '^KERNEL' "${SCRIPT_DIR}/70-nectarlink-uinput.rules")'" "${SCRIPT_DIR}/install.sh"
tar -tzf "${DIST}/Nectarlink-9.9.9-linux-$(uname -m).tar.gz" > "${WORK}/tar-content"
grep -q '^Nectarlink-9.9.9-linux-[^/]*/nectarlink_pt_BR.qm$' "${WORK}/tar-content"
grep -q '^Nectarlink-9.9.9-linux-[^/]*/THIRD-PARTY-NOTICES.txt$' "${WORK}/tar-content"
grep -q '^Nectarlink-9.9.9-linux-[^/]*/LICENSE$' "${WORK}/tar-content"
sed -n "s|^Nectarlink-9.9.9-linux-[^/]*/${WIDGET}/\(.*[^/]\)\$|./\1|p" "${WORK}/tar-content" | grep '\.[a-z]*$' | sort \
    | diff "${WORK}/widget-files" -
for plugin in "${PLUGIN_FILES[@]}"; do
    grep -qxF "Nectarlink-9.9.9-linux-$(uname -m)/plugins/${plugin}" "${WORK}/tar-content"
done
for file in "${LAYER_SHELL_FILES[@]}"; do
    grep -qxF "Nectarlink-9.9.9-linux-$(uname -m)/${file}" "${WORK}/tar-content"
done
if grep -q '/nectarlink_xx.qm$' "${WORK}/tar-content"; then
    echo "error: stale catalogue was included in the tarball" >&2
    exit 1
fi
# One copy of each catalogue, beside the program.
if grep -q '/share/nectarlink/' "${WORK}/tar-content"; then
    echo "error: the tarball carries a second copy of the catalogues" >&2
    exit 1
fi
# The packages are xz inside; the names stay the same.
ar t "${DIST}/nectarlink_9.9.9_$(dpkg --print-architecture).deb" | grep -qx 'data.tar.xz'
test "$(rpm -qp --queryformat '%{PAYLOADCOMPRESSOR}' "${DIST}"/nectarlink-9.9.9-1.*.rpm)" = xz
cp "${SCRIPT_DIR}/install.sh" "${DIST}/install.sh"
(cd "${DIST}" && sha256sum ./*.deb ./*.rpm ./*.tar.gz | sed 's| \./| |' > SHA256SUMS.txt)

# On 64-bit ARM, install.sh takes the aarch64 files (#356). The containers
# here are x86_64, so a uname that answers aarch64 (and a getconf that can
# say the system is 32-bit) stands in for an ARM machine. The stand-in
# program runs anywhere: the x86_64 .deb serves under the ARM name, and the
# tarball is built again under the ARM folder name install.sh looks for.
DIST_ARM="${WORK}/dist-arm64"
mkdir -p "${DIST_ARM}/bin"
cp "${DIST}/nectarlink_9.9.9_$(dpkg --print-architecture).deb" "${DIST_ARM}/nectarlink_9.9.9_arm64.deb"
ARCH=aarch64 OUT_DIR="${DIST_ARM}" "${SCRIPT_DIR}/build-tarball.sh" >/dev/null
test -f "${DIST_ARM}/Nectarlink-9.9.9-linux-aarch64.tar.gz"
cp "${SCRIPT_DIR}/install.sh" "${DIST_ARM}/install.sh"
(cd "${DIST_ARM}" && sha256sum ./*.deb ./*.tar.gz | sed 's| \./| |' > SHA256SUMS.txt)
cat > "${DIST_ARM}/bin/uname" <<'STANDIN'
#!/bin/sh
if [ "${1:-}" = "-m" ]; then echo "${FAKE_MACHINE:-aarch64}"; exit 0; fi
exec /usr/bin/uname "$@"
STANDIN
cat > "${DIST_ARM}/bin/getconf" <<'STANDIN'
#!/bin/sh
if [ "${1:-}" = "LONG_BIT" ] && [ -n "${FAKE_LONG_BIT:-}" ]; then echo "${FAKE_LONG_BIT}"; exit 0; fi
exec /usr/bin/getconf "$@"
STANDIN
chmod +x "${DIST_ARM}/bin/uname" "${DIST_ARM}/bin/getconf"
# An older release beside this one, to go back to.
DIST_BOTH="${WORK}/dist-both"
mkdir -p "${DIST_BOTH}"
cp "${DIST}"/*.deb "${DIST}"/*.rpm "${SCRIPT_DIR}/install.sh" "${DIST_BOTH}/"
VERSION=9.9.8 OUT_DIR="${DIST_BOTH}" "${SCRIPT_DIR}/build-deb.sh" >/dev/null
VERSION=9.9.8 OUT_DIR="${DIST_BOTH}" "${SCRIPT_DIR}/build-rpm.sh" >/dev/null
(cd "${DIST_BOTH}" && sha256sum ./*.deb ./*.rpm | sed 's| \./| |' > SHA256SUMS.txt)
chmod -R a+rX "${WORK}"

# Without GitHub, install.sh takes the release from the second place. A curl
# that can't reach GitHub and has this release there stands in for both; the
# script runs up to where it would install.
mkdir -p "${WORK}/second/bin"
cat > "${WORK}/second/bin/curl" <<'STANDIN'
#!/bin/sh
while [ $# -gt 1 ]; do
    [ "$1" != "-o" ] || to="$2"
    shift
done
case "$1" in
    https://downloads.nectarlink.org/channels/stable.sig.json)
        printf '%s\n' '{ "v": 1, "feed": "{\n  \"channel\": \"stable\",\n  \"version\": \"9.9.9\",\n  \"name\": \"Test\"}" }' > "${to}" ;;
    https://downloads.nectarlink.org/v9.9.9/*) cp "${SECOND_DIST}/${1##*/}" "${to}" ;;
    *) exit 7 ;;
esac
STANDIN
chmod +x "${WORK}/second/bin/curl"
sed '$d' "${SCRIPT_DIR}/install.sh" > "${WORK}/second/install.sh"
# shellcheck disable=SC2016
SECOND_DIST="${DIST}" PATH="${WORK}/second/bin:${PATH}" sh -euc '
    . "$1/install.sh"
    setup_output
    WORK="$1"
    WANT_VERSION="" PACKAGE=deb ARCH=x86_64 DEB_ARCH="$2"
    find_release
    download
    test -s "$WORK/nectarlink_9.9.9_$2.deb"
' sh "${WORK}/second" "$(dpkg --print-architecture)" | tee "${WORK}/second.log"
grep -q "Checksum matches" "${WORK}/second.log"

check() {
    local name="$1" image="$2" script="$3" dist="${4:-${DIST}}"
    echo "--- ${name} (${image})"
    if "${DOCKER}" run --rm -v "${dist}:/dist:ro" -e NECTARLINK_ASSETS_DIR=/dist "${image}" sh -euc "${script}" \
        > "${WORK}/${name}.log" 2>&1; then
        grep -E '^(\[|      [A-Z])' "${WORK}/${name}.log" || true
        # "[3/8]": an installation that's done ends with the number of steps it said it has.
        if ! awk -F'[][/]' '/^\[[0-9]+\/[0-9]+\]/ { last = $2; of = $3 }
            /^NectarLink .* is ready\.$/ && last != of { bad = 1 }
            END { exit bad }' "${WORK}/${name}.log"; then
            echo "--- ${name}: FAILED, its steps are counted wrong" >&2
            exit 1
        fi
        echo "--- ${name}: passed"
    else
        cat "${WORK}/${name}.log"
        echo "--- ${name}: FAILED" >&2
        exit 1
    fi
}

ROOT_ROUND_TRIP='
    sh /dist/install.sh
    nectarlink-desktop --version >/dev/null
    test -s /usr/share/plasma/plasmoids/org.nectarlink.phone/metadata.json
    test -f /usr/lib/udev/rules.d/70-nectarlink-uinput.rules || test -f /etc/udev/rules.d/70-nectarlink-uinput.rules
    sh /dist/install.sh --uninstall
    hash -r
    if command -v nectarlink-desktop; then
        echo "nectarlink-desktop is still installed" >&2
        exit 1
    fi
    # Plasma is not there, so neither are its folders.
    test ! -e /usr/share/plasma
    test ! -e /etc/udev/rules.d/70-nectarlink-uinput.rules
    test ! -e /usr/lib/udev/rules.d/70-nectarlink-uinput.rules'

check deb docker.io/library/ubuntu:24.04 "${ROOT_ROUND_TRIP}"
check rpm registry.fedoraproject.org/fedora:40 "${ROOT_ROUND_TRIP}"
check tarball docker.io/library/archlinux:latest "${ROOT_ROUND_TRIP}"
# --version puts an older release in a newer one's place.
# shellcheck disable=SC2016
check older-deb docker.io/library/ubuntu:24.04 '
    sh /dist/install.sh --no-extras --version 9.9.9
    test "$(dpkg-query -W -f "\${Version}" nectarlink)" = 9.9.9
    sh /dist/install.sh --no-extras --version 9.9.8
    test "$(dpkg-query -W -f "\${Version}" nectarlink)" = 9.9.8' "${DIST_BOTH}"
# shellcheck disable=SC2016
OLDER_RPM='
    sh /dist/install.sh --no-extras --version 9.9.9
    test "$(rpm -q --queryformat "%{VERSION}" nectarlink)" = 9.9.9
    sh /dist/install.sh --no-extras --version 9.9.8
    test "$(rpm -q --queryformat "%{VERSION}" nectarlink)" = 9.9.8'
check older-rpm registry.fedoraproject.org/fedora:40 "${OLDER_RPM}" "${DIST_BOTH}"
check older-zypper registry.opensuse.org/opensuse/tumbleweed:latest "${OLDER_RPM}" "${DIST_BOTH}"
# The firewall: open for the ports the app really has, and closed again after.
cat > "${DIST}/ufw" <<'STANDIN'
#!/bin/sh
# Keeps its rules in a file, as "<port>/<protocol> ALLOW <network>".
rules=/tmp/ufw-rules
touch "$rules"
case "$1" in
    status) echo "Status: active"; cat "$rules" ;;
    allow) echo "$7/$9 ALLOW $3" >> "$rules" ;;
    prepend)
        # What was noted by then, for the checks below.
        cat /root/.local/share/Nectarlink/firewall_verified >> /tmp/noted-first 2>/dev/null
        { echo "$8/${10} ALLOW $4"; cat "$rules"; } > "$rules.new"
        mv "$rules.new" "$rules"
        ;;
    delete) grep -vxF "$8/${10} ALLOW $4" "$rules" > "$rules.new"; mv "$rules.new" "$rules" ;;
esac
STANDIN
chmod 755 "${DIST}/ufw"
# shellcheck disable=SC2016
check firewall docker.io/library/ubuntu:24.04 '
    cp /dist/ufw /usr/sbin/ufw
    share=/root/.local/share/Nectarlink
    mkdir -p "$share"
    echo "51234 51235" > "$share/port"
    echo "22/tcp ALLOW Anywhere" > /tmp/ufw-rules
    sh /dist/install.sh
    cat /tmp/ufw-rules
    grep -qxF "51234/udp ALLOW 192.168.0.0/16" /tmp/ufw-rules
    grep -qxF "51235/udp ALLOW fe80::/10" /tmp/ufw-rules
    # Before a rule of the user that denies, and noted before the first one.
    test "$(tail -n 1 /tmp/ufw-rules)" = "22/tcp ALLOW Anywhere"
    test "$(head -n 1 /tmp/noted-first)" = "earlier 51234"
    grep -qx 51234 "$share/firewall_verified"
    if grep -E "^(7718/|51235/.* 1)" /tmp/ufw-rules; then
        echo "install.sh opened a port nothing uses" >&2
        exit 1
    fi
    # What Connection Doctor opened at another time.
    ufw allow from 10.0.0.0/8 to any port 40000 proto udp
    echo "earlier 40000" >> "$share/firewall_verified"
    sh /dist/install.sh --uninstall
    test "$(cat /tmp/ufw-rules)" = "22/tcp ALLOW Anywhere"'
# With firewalld, in the zone of the network in use, and out of every zone after.
cat > "${DIST}/firewall-cmd" <<'STANDIN'
#!/bin/sh
# Keeps the rules in a file, as "<zone> <rule>": for good and for now are one.
rules=/tmp/firewalld-rules
touch "$rules"
zone=public
for arg in "$@"; do
    case "$arg" in
        # As firewalld answers where IPv6 is off.
        --add-rich-rule=*ipv6*) if [ -e /tmp/no-ipv6 ]; then exit 1; fi ;;
    esac
    case "$arg" in
        --zone=*) zone="${arg#--zone=}" ;;
        --state) echo running ;;
        --get-default-zone) echo public ;;
        --get-zones) echo "home public work" ;;
        --get-zone-of-interface=eth0) echo home ;;
        --get-zone-of-interface=*) exit 2 ;;
        --list-rich-rules) sed -n "s/^${zone} //p" "$rules" ;;
        --add-rich-rule=*)
            rule="${zone} ${arg#--add-rich-rule=}"
            grep -qxF "$rule" "$rules" || echo "$rule" >> "$rules"
            ;;
        --remove-rich-rule=*)
            grep -vxF "${zone} ${arg#--remove-rich-rule=}" "$rules" > "$rules.new"
            mv "$rules.new" "$rules"
            ;;
    esac
done
STANDIN
cat > "${DIST}/ip" <<'STANDIN'
#!/bin/sh
echo "default via 192.168.1.1 dev eth0 proto dhcp metric 100"
STANDIN
chmod 755 "${DIST}/firewall-cmd" "${DIST}/ip"
# shellcheck disable=SC2016
check firewalld docker.io/library/ubuntu:24.04 '
    mkdir /standins && cp /dist/firewall-cmd /dist/ip /standins/
    export PATH="/standins:$PATH"
    theirs="work rule service name=\"ssh\" accept"
    echo "$theirs" > /tmp/firewalld-rules
    touch /tmp/no-ipv6
    sh /dist/install.sh
    grep -qx 7718 /root/.local/share/Nectarlink/firewall_verified
    rm /tmp/no-ipv6
    cat /tmp/firewalld-rules
    grep -F "home rule" /tmp/firewalld-rules | grep -F "port=\"7718\" protocol=\"udp\" accept"
    if grep "^public" /tmp/firewalld-rules; then
        echo "install.sh opened a zone that is not in use" >&2
        exit 1
    fi
    # From before the network was moved to another zone.
    firewall-cmd --add-rich-rule="rule family=\"ipv4\" source address=\"10.0.0.0/8\" port port=\"7718\" protocol=\"udp\" accept"
    sh /dist/install.sh --uninstall
    test "$(cat /tmp/firewalld-rules)" = "$theirs"'
# An update opens the port in use where the firewall was opened for another one,
# and leaves one alone that was closed again.
# shellcheck disable=SC2016
check firewall-update docker.io/library/ubuntu:24.04 '
    apt-get update -qq
    DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends /dist/*.deb >/dev/null
    cp /dist/ufw /usr/sbin/ufw
    useradd -m user
    share=/home/user/.local/share/Nectarlink
    su user -c "mkdir -p $share && printf \"7718\n53317\n\" > $share/firewall_verified && echo 51234 > $share/port"
    echo "7718/udp ALLOW 10.0.0.0/8" > /tmp/ufw-rules
    export SUDO_UID="$(id -u user)"
    dpkg -i /dist/*.deb
    grep -qxF "51234/udp ALLOW 10.0.0.0/8" /tmp/ufw-rules
    grep -qx 51234 "$share/firewall_verified"
    grep -qx "earlier 53317" "$share/firewall_verified"
    : > /tmp/ufw-rules
    su user -c "echo 51236 > $share/port"
    dpkg -i /dist/*.deb
    test ! -s /tmp/ufw-rules'
# The container's shell expands these.
# shellcheck disable=SC2016
check home-folder docker.io/library/ubuntu:24.04 '
    useradd -m user
    su user -c "NECTARLINK_ASSETS_DIR=/dist sh /dist/install.sh"
    su user -c "~/.local/bin/nectarlink-desktop --version" >/dev/null
    test -f /home/user/.local/share/applications/nectarlink.desktop
    # The menu entry starts the launcher by its full path, which the session PATH may not have.
    grep -qxF "Exec=\"/home/user/.local/bin/nectarlink-desktop\" %U" /home/user/.local/share/applications/nectarlink.desktop
    grep -qxF "Exec=\"/home/user/.local/bin/nectarlink-desktop\" --task find-phone" /home/user/.local/share/applications/nectarlink.desktop
    # An update that can not copy everything (a full disk) leaves the version there whole.
    app=/home/user/.local/share/nectarlink-app
    whole() { (cd "$app" && find . -type f -exec sha256sum {} + | sort -k2 && ls -A); }
    whole > /tmp/before
    mkdir /tmp/unpacked /tmp/full
    tar -xzf /dist/Nectarlink-9.9.9-linux-"$(uname -m)".tar.gz -C /tmp/unpacked
    printf "%s\n" "#!/bin/sh" "case \"\$*\" in */qml*) exit 1 ;; esac" "exec /bin/cp \"\$@\"" > /tmp/full/cp
    chmod 755 /tmp/full/cp
    if su user -c "PATH=/tmp/full:\$PATH bash /tmp/unpacked/Nectarlink-*/install.sh"; then
        echo "the stand-in for a full disk was not used" >&2
        exit 1
    fi
    whole | diff /tmp/before -
    # With room again it installs, and leaves nothing of its own behind.
    widget=/home/user/.local/share/plasma/plasmoids/org.nectarlink.phone
    su user -c "touch $widget/contents/ui/Older.qml"
    su user -c "bash /tmp/unpacked/Nectarlink-*/install.sh"
    whole | diff /tmp/before -
    test -s "$widget/metadata.json"
    test ! -e "$widget/contents/ui/Older.qml"
    # Ended at any of its renames, the next start of the app, or else the next install, gets it done.
    mkdir /tmp/cut && printf "%s\n" "#!/bin/sh" "n=\$((\$(cat /tmp/cut/n) + 1)); echo \$n > /tmp/cut/n" \
        "[ \$n != \"\$CUT\" ] || { kill -9 \$PPID; exit 1; }" "exec /bin/mv \"\$@\"" > /tmp/cut/mv
    chmod 755 /tmp/cut/mv
    for next in "$app/../../bin/nectarlink-desktop" "bash /tmp/unpacked/Nectarlink-*/install.sh"; do
        cut=1
        while echo 0 > /tmp/cut/n; chmod 666 /tmp/cut/n
            su user -c "echo older > $app/VERSION; echo older > $app/qml/older"
            ! su user -c "CUT=$cut PATH=/tmp/cut:\$PATH bash /tmp/unpacked/Nectarlink-*/install.sh"; do
            # Cut before anything is ready, the version there stays, and is whole.
            if [ -e "$app/.ready" ]; then su user -c "$next"; whole | diff /tmp/before -; else test -e "$app/qml/older"; fi
            cut=$((cut + 1))
        done
        test "$cut" -gt 6
        whole | diff /tmp/before -
    done
    # Starting at login on a window manager, as the app sets it up: the user
    # unit and its link, and a block in the compositor config.
    units=/home/user/.config/systemd/user
    mkdir -p /home/user/.config/sway "$units/graphical-session.target.wants"
    printf "%s\n" "font pango:monospace 8" "" \
        "# >>> NectarLink at login (managed by NectarLink: Settings > General; turning it off removes it) >>>" \
        "exec /home/user/.local/bin/nectarlink-desktop --minimized" "# <<< NectarLink at login <<<" \
        > /home/user/.config/sway/config
    touch "$units/nectarlink-autostart.service"
    ln -s ../nectarlink-autostart.service "$units/graphical-session.target.wants/nectarlink-autostart.service"
    chown -R user:user /home/user/.config
    # With sudo there now, removing the copy in the home folder still needs no password.
    apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq sudo >/dev/null
    su user -c "NECTARLINK_ASSETS_DIR=/dist sh /dist/install.sh --uninstall" </dev/null > /tmp/uninstall.log 2>&1 \
        || { cat /tmp/uninstall.log; exit 1; }
    cat /tmp/uninstall.log
    if grep -F "sudo" /tmp/uninstall.log; then
        echo "removing the copy in the home folder asked for sudo" >&2
        exit 1
    fi
    ! test -e /home/user/.local/bin/nectarlink-desktop
    ! test -e /home/user/.local/share/plasma
    test "$(cat /home/user/.config/sway/config)" = "font pango:monospace 8"
    ! test -e "$units/nectarlink-autostart.service"
    ! test -L "$units/graphical-session.target.wants/nectarlink-autostart.service"'
# sudo is there, but this account may not use it (a work or university PC): the
# home folder does, unless a copy for the whole computer is there already.
# The container's shell expands these.
# shellcheck disable=SC2016
check sudo-refuses docker.io/library/ubuntu:24.04 '
    useradd -m user
    printf "#!/bin/sh\necho \"user is not in the sudoers file.\" >&2\nexit 1\n" > /usr/bin/sudo
    chmod +x /usr/bin/sudo
    su user -c "NECTARLINK_ASSETS_DIR=/dist sh /dist/install.sh" > /tmp/install.log 2>&1 \
        || { cat /tmp/install.log; exit 1; }
    cat /tmp/install.log
    grep -F "goes into your home folder" /tmp/install.log
    su user -c "~/.local/bin/nectarlink-desktop --version" >/dev/null
    mkdir /opt/nectarlink
    if su user -c "NECTARLINK_ASSETS_DIR=/dist sh /dist/install.sh --user" > /tmp/install.log 2>&1; then
        cat /tmp/install.log
        echo "installer put a second copy beside the one for the whole computer" >&2
        exit 1
    fi
    grep -F "already installed for the whole computer" /tmp/install.log'
# The .deb was removed with apt, which leaves dpkg remembering it: a copy in
# the home folder goes in.
check after-apt-remove docker.io/library/ubuntu:24.04 '
    apt-get update -qq
    DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends /dist/*.deb >/dev/null
    apt-get remove -y -qq nectarlink >/dev/null
    dpkg -s nectarlink >/dev/null
    useradd -m user
    su user -c "NECTARLINK_ASSETS_DIR=/dist sh /dist/install.sh"
    su user -c "~/.local/bin/nectarlink-desktop --version" >/dev/null'
# With sudo, root installs a copy of the download only it can change.
# shellcheck disable=SC2016
check with-sudo docker.io/library/ubuntu:24.04 '
    apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq sudo >/dev/null
    useradd -m user
    echo "user ALL=(ALL) NOPASSWD: ALL" > /etc/sudoers.d/user
    su user -c "NECTARLINK_ASSETS_DIR=/dist sh /dist/install.sh --no-extras"
    nectarlink-desktop --version >/dev/null
    ! test -e /var/cache/nectarlink-install
    su user -c "NECTARLINK_ASSETS_DIR=/dist sh /dist/install.sh --uninstall"
    hash -r
    ! command -v nectarlink-desktop'
check bad-version docker.io/library/ubuntu:24.04 '
    if sh /dist/install.sh --version ../../tmp/x > /tmp/install.log 2>&1; then
        cat /tmp/install.log
        echo "installer accepted a version that is not a release number" >&2
        exit 1
    fi
    cat /tmp/install.log
    grep -F -e "--version takes a release number" /tmp/install.log'
check bad-checksum docker.io/library/ubuntu:24.04 '
    mkdir /tampered && cp /dist/* /tampered/
    echo tampered >> /tampered/nectarlink_9.9.9_amd64.deb
    if NECTARLINK_ASSETS_DIR=/tampered sh /tampered/install.sh > /tmp/tampered.log 2>&1; then
        cat /tmp/tampered.log
        echo "installer accepted a tampered package" >&2
        exit 1
    fi
    cat /tmp/tampered.log
    grep -F "match SHA256SUMS.txt; it may be damaged." /tmp/tampered.log
    ! command -v nectarlink-desktop'
# The container's shell expands these.
# shellcheck disable=SC2016
check arm64-deb docker.io/library/ubuntu:24.04 '
    export PATH="/dist/bin:$PATH"
    sh /dist/install.sh --no-extras > /tmp/install.log 2>&1 || { cat /tmp/install.log; exit 1; }
    cat /tmp/install.log
    grep -F "aarch64, glibc" /tmp/install.log
    grep -F "Downloading nectarlink_9.9.9_arm64.deb" /tmp/install.log
    nectarlink-desktop --version >/dev/null
    sh /dist/install.sh --uninstall
    hash -r
    ! command -v nectarlink-desktop' "${DIST_ARM}"
# The container's shell expands these.
# shellcheck disable=SC2016
check arm64-home-folder docker.io/library/ubuntu:24.04 '
    useradd -m user
    su user -c "PATH=/dist/bin:\$PATH NECTARLINK_ASSETS_DIR=/dist sh /dist/install.sh" > /tmp/install.log 2>&1 \
        || { cat /tmp/install.log; exit 1; }
    cat /tmp/install.log
    grep -F "Downloading Nectarlink-9.9.9-linux-aarch64.tar.gz" /tmp/install.log
    su user -c "~/.local/bin/nectarlink-desktop --version" >/dev/null' "${DIST_ARM}"
# The container's shell expands these.
# shellcheck disable=SC2016
check arm64-32-bit-system docker.io/library/ubuntu:24.04 '
    if PATH="/dist/bin:$PATH" FAKE_LONG_BIT=32 sh /dist/install.sh > /tmp/install.log 2>&1; then
        cat /tmp/install.log
        echo "installer accepted a 32-bit system" >&2
        exit 1
    fi
    cat /tmp/install.log
    grep -F "this is a 32-bit system, and NectarLink needs a 64-bit one." /tmp/install.log
    ! command -v nectarlink-desktop' "${DIST_ARM}"
# The container's shell expands these.
# shellcheck disable=SC2016
check other-processor docker.io/library/ubuntu:24.04 '
    if PATH="/dist/bin:$PATH" FAKE_MACHINE=armv7l sh /dist/install.sh > /tmp/install.log 2>&1; then
        cat /tmp/install.log
        echo "installer accepted a 32-bit ARM processor" >&2
        exit 1
    fi
    cat /tmp/install.log
    grep -F "needs a 64-bit PC: Intel, AMD or ARM (this is armv7l)." /tmp/install.log' "${DIST_ARM}"
echo "All install.sh checks passed."
