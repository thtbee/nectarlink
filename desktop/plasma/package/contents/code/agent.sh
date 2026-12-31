#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
#
# Runs nectarlink-agent wherever this PC's NectarLink keeps it.
#
#   sh agent.sh <run> <arguments for nectarlink-agent>...
#   sh agent.sh <run> start     opens NectarLink's window, starting it if it's closed
#
# <run> is ignored. It makes two equal commands differ: Plasma would take the
# second for the first and give it the old answer.
#
# With no nectarlink-agent it answers as one would, in JSON: `app_closed` when
# NectarLink is in the app menu, or else `not_installed`.
shift

data="${XDG_DATA_HOME:-$HOME/.local/share}"

in_app_menu() {
    dirs="$data:${XDG_DATA_DIRS:-/usr/local/share:/usr/share}:"
    while [ -n "$dirs" ]; do
        [ ! -f "${dirs%%:*}/applications/nectarlink.desktop" ] || return 0
        dirs="${dirs#*:}"
    done
    return 1
}

if [ "$1" = start ]; then
    if in_app_menu; then
        for launcher in "kstart --application" gtk-launch; do
            # Two words where there are two.
            # shellcheck disable=SC2086
            if command -v "${launcher%% *}" >/dev/null; then exec $launcher nectarlink; fi
        done
    fi
    exec setsid -f nectarlink-desktop >/dev/null 2>&1
fi

# On the PATH (Nix), from the .deb or .rpm, from the AUR or the tarball as
# root, and from the tarball in the home folder.
for agent in "$(command -v nectarlink-agent)" \
    /usr/lib/nectarlink/nectarlink-agent \
    /opt/nectarlink/nectarlink-agent \
    "$data/nectarlink-app/nectarlink-agent" \
    "$HOME/.local/bin/nectarlink-agent" \
    "$HOME/.nix-profile/bin/nectarlink-agent"; do
    if [ -n "$agent" ] && [ -x "$agent" ]; then exec "$agent" "$@"; fi
done

# An AppImage has it inside, next to the app: there while NectarLink runs.
# Linux cuts a process's name to 15 letters.
for pid in $(pgrep -u "$(id -u)" -x nectarlink-desk); do
    app="$(readlink "/proc/$pid/exe")" || continue
    if [ -x "${app%/*}/nectarlink-agent" ]; then exec "${app%/*}/nectarlink-agent" "$@"; fi
done

if in_app_menu; then
    echo '{"ok":false,"error":"app_closed"}'
    exit 3
fi
echo '{"ok":false,"error":"not_installed"}'
exit 127
