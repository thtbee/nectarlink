#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
# Run as root by the packages when they're updated. Up to 0.1.7, install.sh
# opened a port of the firewall that the app didn't use. Where it, or Connection
# Doctor, opened the firewall, this opens the ports that are in use, to the same
# networks, so nobody has to be asked again. Without that it changes nothing,
# and it never fails an update.

NETS="192.168.0.0/16 10.0.0.0/8 172.16.0.0/12"

# The numbers in the text $1 that can be a port, one a line and each once.
numbers() {
    printf '%s\n' "$1" | tr -cs '0-9' '\n' | grep -E '^[1-9][0-9]{3,4}$' | sort -un
}

# Runs $1 in a shell of the user's: root would follow any link in their folder.
as_user() {
    NL_DATA="$data" NL_NOTE="$new_note" su -s /bin/sh "$user" -c "$1" 2>/dev/null </dev/null
}

# Whether port $1 is still open, by the rules in $rules.
still_open() {
    case "$kind" in
        ufw) printf '%s\n' "$rules" | grep -q "^$1/udp .*ALLOW" ;;
        firewalld) printf '%s\n' "$rules" | grep -q "port=\"$1\" protocol=\"udp\" accept" ;;
    esac
}

# Opens port $1 to the network $2, of the family $3.
open_port() {
    for proto in tcp udp; do
        case "$kind" in
            ufw) ufw allow from "$2" to any port "$1" proto "$proto" ;;
            firewalld)
                rule="rule family=\"$3\" source address=\"$2\" port port=\"$1\" protocol=\"$proto\" accept"
                firewall-cmd --permanent --add-rich-rule="$rule" && firewall-cmd --add-rich-rule="$rule"
                ;;
        esac >/dev/null 2>&1 </dev/null || return 1
    done
}

main() {
    PATH="$PATH:/usr/sbin:/sbin"
    LC_ALL=C
    export PATH LC_ALL
    [ "$(id -u)" -eq 0 ] || return 0
    # Who runs the update: the app's own goes through pkexec.
    uid="${PKEXEC_UID:-${SUDO_UID:-}}"
    case "$uid" in "" | 0 | *[!0-9]*) return 0 ;; esac
    user="$(getent passwd "$uid" | cut -d: -f1)"
    home="$(getent passwd "$uid" | cut -d: -f6)"
    [ -n "$user" ] && [ -n "$home" ] || return 0
    data="$home/.local/share/Nectarlink"
    new_note=""

    # shellcheck disable=SC2016  # the user's shell expands it
    note="$(as_user 'head -c 1000 "$NL_DATA/firewall_verified"')"
    noted="$(numbers "$(printf '%s\n' "$note" | grep -v '^earlier')")"
    [ -n "$noted" ] || return 0
    # "<port> [<its IPv6 port>]", of the app and of `nectarlink daemon`.
    # shellcheck disable=SC2016
    app="$(as_user 'head -c 20 "$NL_DATA/port"')"
    # shellcheck disable=SC2016
    node="$(as_user 'head -c 20 "$NL_DATA/node/port"')"
    main_ports="$(numbers "${app%% *} ${node%% *}")"
    all_ports="$(numbers "$app $node")"

    if command -v ufw >/dev/null 2>&1 && rules="$(ufw status 2>/dev/null </dev/null)" \
        && printf '%s\n' "$rules" | grep -q '^Status: active'; then
        kind=ufw
    elif command -v firewall-cmd >/dev/null 2>&1 && firewall-cmd --state >/dev/null 2>&1 </dev/null; then
        kind=firewalld
        rules="$(firewall-cmd --list-rich-rules 2>/dev/null </dev/null)"
    else
        return 0
    fi

    # Who closed them all again doesn't want any open.
    open=""
    for port in $noted; do
        if still_open "$port"; then open="$open $port"; fi
    done
    [ -n "$open" ] || return 0
    added=""
    failed=""
    for port in $all_ports; do
        case " $open " in *" $port "*) continue ;; esac
        if printf '%s\n' "$main_ports" | grep -qx "$port"; then
            for net in $NETS; do open_port "$port" "$net" ipv4 || { failed="$failed $port"; continue 2; }; done
        fi
        # Fails where IPv6 is off, and then nothing comes in that way.
        open_port "$port" fe80::/10 ipv6 || true
        added="$added $port"
    done
    [ -n "$added$failed" ] || return 0
    [ -z "$added" ] || echo "NectarLink: opened the firewall for the port it uses, to your local network only."

    # What the app goes by, since it can't read the rules, and the uninstaller.
    new_note="$(numbers "$open $added")"
    # One that failed may be open in part.
    for port in $(numbers "$note $failed"); do
        printf '%s\n' "$new_note" | grep -qx "$port" || new_note="$new_note
earlier $port"
    done
    # shellcheck disable=SC2016
    as_user 'printf "%s\n" "$NL_NOTE" > "$NL_DATA/firewall_verified"'
}

main || true
exit 0
