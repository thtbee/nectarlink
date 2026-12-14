#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
# #1418 rig: a PC on a phone's hotspot shares it to a second phone through a
# hotspot of its own, and the first phone must stay connected. Network
# namespaces, no radios, three headless nodes (the CLI):
#
#   nl-vivo  "phone1", the Vivo: the PC's router at 10.111.193.168/24 with NAT
#            out a dummy mobile-data uplink that swallows what it routes (as
#            the carrier would for 192.168.138.x). Its node runs here too.
#   nl-pc    the PC: pcwan 10.111.193.110/24 (default via .168) and pchs
#            192.168.138.1/24, the side it shares to, with forwarding on and
#            masquerade out pcwan (what Windows ICS does).
#   nl-ph2   "phone2", the J4+: 192.168.138.50/24, default via 192.168.138.1.
#
# Phases: pair both phones with everything up; take the shared side down;
# start the PC and phone1 and wait for their link; bring the shared side up
# (the adapter appears); start phone2; watch phone1 for WATCH seconds.
#
# Prints one RESULT line: whether phone1's session dropped after phone2
# joined. Exits 0 either way; 1 only when the rig itself didn't come up
# (phone1 never online, or phone2 never online).
#
# Windows ICS quirks (its NAT, the strong host model) aren't what Linux
# masquerade does, so a drop that doesn't show here can still be Windows'.
#
# Run as root: BIN=target/debug/nectarlink LABEL=main sudo -E bash hotspot-1418-rig.sh
set -u
BIN=${BIN:?the nectarlink CLI}
LABEL=${LABEL:-build}
WATCH=${WATCH:-120}
LOGS=${LOGS:-/tmp/nl-1418-logs}
LOG_FILTER=${LOG_FILTER:-info,iroh::socket::remote_map=trace,iroh_mdns_address_lookup=debug}
[ "$(id -u)" = 0 ] || { echo "run as root"; exit 2; }
[ -x "$BIN" ] || { echo "missing $BIN"; exit 2; }

T=$(mktemp -d /tmp/nl-1418.XXXX)
PC=$T/pc; VIVO=$T/vivo; PH2=$T/ph2; H=$T/home
mkdir -p "$PC" "$VIVO" "$PH2" "$H" "$LOGS"
PIDS=()
# shellcheck disable=SC2329 # run by the trap below
cleanup() {
  for p in "${PIDS[@]}"; do kill "$p" 2>/dev/null; done
  sleep 2
  for p in "${PIDS[@]}"; do kill -9 "$p" 2>/dev/null; done
  for ns in nl-vivo nl-pc nl-ph2; do ip netns del "$ns" 2>/dev/null; done
  for f in "$T"/*.log; do [ -e "$f" ] && sed 's/\x1b\[[0-9;]*m//g' "$f" > "$LOGS/$(basename "$f")"; done
  rm -rf "$T"
}
trap cleanup EXIT
run_node() { # $1 namespace, then the CLI's arguments
  local ns=$1
  shift
  ip netns exec "$ns" env HOME="$H" "$BIN" --log "$LOG_FILTER" "$@"
}
clean() { sed 's/\x1b\[[0-9;]*m//g' "$1"; }
after() { clean "$1" | tail -n +"$(($2 + 1))"; }

# ---- the networks
for ns in nl-vivo nl-pc nl-ph2; do
  ip netns del "$ns" 2>/dev/null
  ip netns add "$ns"
  ip -n "$ns" link set lo up
done
ip link add vivo0 netns nl-vivo type veth peer name pcwan netns nl-pc
ip link add pchs netns nl-pc type veth peer name ph2wl netns nl-ph2
ip -n nl-vivo addr add 10.111.193.168/24 dev vivo0
ip -n nl-vivo link set vivo0 up
ip -n nl-vivo link add rmnet0 type dummy
ip -n nl-vivo addr add 100.70.0.2/30 dev rmnet0
ip -n nl-vivo link set rmnet0 up
ip -n nl-vivo route add default via 100.70.0.1 dev rmnet0
ip netns exec nl-vivo sysctl -qw net.ipv4.ip_forward=1
ip netns exec nl-vivo iptables -t nat -A POSTROUTING -s 10.111.193.0/24 -o rmnet0 -j MASQUERADE
ip -n nl-pc addr add 10.111.193.110/24 dev pcwan
ip -n nl-pc link set pcwan up
ip -n nl-pc route add default via 10.111.193.168 dev pcwan
ip -n nl-pc addr add 192.168.138.1/24 dev pchs
ip -n nl-ph2 addr add 192.168.138.50/24 dev ph2wl
ip -n nl-ph2 link set ph2wl up
ip netns exec nl-pc sysctl -qw net.ipv4.ip_forward=1
ip netns exec nl-pc iptables -t nat -A POSTROUTING -s 192.168.138.0/24 -o pcwan -j MASQUERADE
shared_side() {
  ip -n nl-pc link set pchs "$1"
  if [ "$1" = up ]; then ip -n nl-ph2 route replace default via 192.168.138.1 dev ph2wl; fi
}

# ---- phase 1: pair both phones with the shared side up
shared_side up
sleep 1
pair() { # $1 namespace, $2 data dir, $3 name
  timeout 150 ip netns exec nl-pc env HOME="$H" "$BIN" --data-dir "$PC" pair > "$T/pair-$3.log" 2>&1 &
  local host=$!
  local uri=""
  for _ in $(seq 1 60); do
    uri=$(clean "$T/pair-$3.log" | grep -ao 'join "[^"]*"' | head -1 | sed 's/join "//; s/"$//')
    [ -n "$uri" ] && break
    sleep 0.5
  done
  [ -n "$uri" ] || { echo "no pairing link for $3"; clean "$T/pair-$3.log" | tail -20; exit 1; }
  timeout 90 ip netns exec "$1" env HOME="$H" "$BIN" --data-dir "$2" --as-phone join "$uri" > "$T/join-$3.log" 2>&1
  echo "pair $3: $(clean "$T/join-$3.log" | grep -av '^ *$' | tail -1 | cut -c1-120)"
  wait "$host"
}
pair nl-vivo "$VIVO" vivo
pair nl-ph2 "$PH2" ph2

# ---- phase 2: the shared side down, the PC and phone1 up
shared_side down
sleep 2
run_node nl-pc --data-dir "$PC" run > "$T/pc.log" 2>&1 &
PIDS+=($!)
run_node nl-vivo --data-dir "$VIVO" --as-phone run > "$T/phone1.log" 2>&1 &
PIDS+=($!)
for _ in $(seq 1 90); do clean "$T/phone1.log" | grep -aq "online (" && break; sleep 1; done
if ! clean "$T/phone1.log" | grep -aq "online ("; then
  echo "RESULT[$LABEL]: RIG FAILED: phone1 never came online"
  clean "$T/phone1.log" | grep -av "sending datagram" | tail -30 | cut -c1-200
  exit 1
fi
echo "phone1 online: $(clean "$T/phone1.log" | grep -a "online (" | tail -1 | cut -c1-120)"
sleep 10

# ---- phase 3: the shared adapter appears, then phone2 joins
MARK1=$(wc -l < "$T/phone1.log")
MARKPC=$(wc -l < "$T/pc.log")
shared_side up
echo "shared side up at $(date -u +%T)"
sleep 5
run_node nl-ph2 --data-dir "$PH2" --as-phone run > "$T/phone2.log" 2>&1 &
PIDS+=($!)
JOINED=$(date -u +%T)
sleep "$WATCH"

# ---- what happened
drops=$(after "$T/phone1.log" "$MARK1" | grep -aE ": offline$" -c)
ph2_on=$(clean "$T/phone2.log" | grep -ac "online (")
echo "phone2 started at $JOINED; watched phone1 for ${WATCH}s"
echo "--- phone1: link changes after the shared side came up"
after "$T/phone1.log" "$MARK1" | grep -aE "online \(|offline$" | tail -12 | cut -c1-160
echo "--- phone2: link changes"
clean "$T/phone2.log" | grep -aE "online \(|offline$" | tail -8 | cut -c1-160
echo "--- PC: link changes after the shared side came up"
after "$T/pc.log" "$MARKPC" | grep -aE "online \(|offline$" | tail -12 | cut -c1-160
for side in phone1 phone2 pc; do
  echo "--- $side: addresses learned over mDNS"
  clean "$T/$side.log" | grep -a "adding endpoint to Mdns address book" | grep -aoE "addrs: \[[^]]*\]" | sort | uniq -c | cut -c1-220
  echo "--- $side: addresses offered over NAT traversal (remote, then local)"
  clean "$T/$side.log" | grep -a "remote addrs updated" | grep -aoE "evt=.*" | sort | uniq -c | head -12 | cut -c1-220
  clean "$T/$side.log" | grep -a "updated local QNT addresses" | grep -aoE "direct_addrs=.*" | sort | uniq -c | head -12 | cut -c1-220
  echo "--- $side: paths opened and closed"
  clean "$T/$side.log" | grep -aE "opening new path|closing direct path|path discarded" | grep -aoE "(opening new path|closing direct path|path discarded).*" | sed 's/ *path_stats=.*//' | sort | uniq -c | sort -rn | head -12 | cut -c1-220
done

if [ "$ph2_on" = 0 ]; then
  echo "RESULT[$LABEL]: RIG FAILED: phone2 never came online (phone1 offline events: $drops)"
  exit 1
fi
if [ "$drops" = 0 ]; then
  echo "RESULT[$LABEL]: phone1 STAYED CONNECTED for ${WATCH}s after phone2 joined"
else
  echo "RESULT[$LABEL]: phone1 DROPPED ($drops offline event(s)) after phone2 joined"
fi
exit 0
