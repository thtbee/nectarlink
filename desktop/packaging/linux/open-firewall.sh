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

# The rules of the firewalld zone $1.
zone_rules() {
    firewall-cmd --zone="$1" --list-rich-rules 2>/dev/null </dev/null
}

# Whether the rules $2 have port $1 open.
is_open() {
    case "$kind" in
        ufw) printf '%s\n' "$2" | grep -q "^$1/udp .*ALLOW" ;;
        firewalld) printf '%s\n' "$2" | grep -q "port=\"$1\" protocol=\"udp\" accept" ;;
    esac
}

# Opens port $1 to the network $2, of the family $3, in the zone $4 (firewalld).
# UDP is all the phone uses to reach it. Before the rules that are there, as the
# first that fits decides.
open_port() {
    case "$kind" in
        ufw) ufw prepend allow from "$2" to any port "$1" proto udp ;;
        firewalld)
            rule="rule family=\"$3\" source address=\"$2\" port port=\"$1\" protocol=\"udp\" accept"
            firewall-cmd --permanent --zone="$4" --add-rich-rule="$rule" \
                && firewall-cmd --zone="$4" --add-rich-rule="$rule"
            ;;
    esac >/dev/null 2>&1 </dev/null
}

# Sets ZONES to the firewalld zones of the networks this computer is on: a rule
# in another one lets nobody in.
find_zones() {
    ZONES=""
    for dev in $(ip -o route show default 2>/dev/null </dev/null | sed -n 's/.* dev \([^ ]*\).*/\1/p' | sort -u); do
        zone="$(firewall-cmd --get-zone-of-interface="$dev" 2>/dev/null </dev/null)" || zone=""
        zone="${zone:-$default_zone}"
        case " $ZONES " in *" $zone "*) ;; *) ZONES="$ZONES $zone" ;; esac
    done
    ZONES="${ZONES:-$default_zone}"
}

# Writes the note: the ports in $1 are open, and those in $2 may be. Called in the
# middle of a round over $port, which is the same variable here.
write_note() {
    new_note="$(numbers "$1")"
    for maybe in $(numbers "$2"); do
        printf '%s\n' "$new_note" | grep -qx "$maybe" || new_note="${new_note:+$new_note
}earlier $maybe"
    done
    # shellcheck disable=SC2016
    as_user 'printf "%s\n" "$NL_NOTE" > "$NL_DATA/firewall_verified"'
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
        # It has no zones: one round of the loop below.
        ZONES=all
    elif command -v firewall-cmd >/dev/null 2>&1 && firewall-cmd --state >/dev/null 2>&1 </dev/null; then
        kind=firewalld
        default_zone="$(firewall-cmd --get-default-zone 2>/dev/null </dev/null)"
        find_zones
        # Up to 0.1.7 the rules went to the default zone, whichever was in use.
        rules="$(for zone in $default_zone $ZONES; do zone_rules "$zone"; done)"
    else
        return 0
    fi

    # Who closed them all again doesn't want any open.
    open=""
    for port in $noted; do
        if is_open "$port" "$rules"; then open="$open $port"; fi
    done
    [ -n "$open" ] || return 0
    added=""
    failed=""
    began=""
    for zone in $ZONES; do
        here="$rules"
        [ "$kind" = ufw ] || here="$(zone_rules "$zone")"
        for port in $all_ports; do
            if is_open "$port" "$here"; then continue; fi
            # Before the first rule: whatever comes in between, the uninstaller knows them.
            [ -n "$began" ] || { write_note "$noted" "$note $all_ports"; began=1; }
            if printf '%s\n' "$main_ports" | grep -qx "$port"; then
                for net in $NETS; do
                    open_port "$port" "$net" ipv4 "$zone" || { failed="$failed $port"; continue 2; }
                done
            fi
            # Fails where IPv6 is off, and then nothing comes in that way.
            open_port "$port" fe80::/10 ipv6 "$zone" || true
            added="$added $port"
        done
    done
    [ -n "$added$failed" ] || return 0
    [ -z "$added" ] || echo "NectarLink: opened the firewall for the port it uses, to your local network only."

    # What the app goes by, since it can't read the rules, and the uninstaller.
    # One that failed may be open in part.
    write_note "$open $added" "$note $failed"
}

main || true
exit 0
