#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
# Measures again and again how much memory the share sheet takes to hand over a large file:
# right after the simulator's first start, and once it has been up for a while.
#
#   ios/scripts/test-share-memory.sh <Build/Products>
#
# OUT is the folder for the results (default: ios/build), DEVICE and SYSTEM pick the simulator.
# TIMES says how often each time, PAUSE how many seconds lie between the two.
set -euo pipefail

products=$(cd "${1:?the Build/Products folder of a build for testing}" && pwd)
cd "$(dirname "$0")/.."
out=${OUT:-build}
mkdir -p "$out"
runs=("$products"/*.xctestrun)
[ -f "${runs[0]}" ] || { echo "no .xctestrun in $products" >&2; exit 1; }

# shellcheck source=ios/scripts/simulator.sh
source scripts/simulator.sh
no_app_log "${runs[0]}"
simulator_start
simulator_wait

# What its memory is made of, while the share sheet is there. In the simulator it's a program
# of this Mac. Next to it, once for each: the app, and Apple's home screen, to tell what's ours
# from what every program there takes.
(
    seen=
    while sleep 1; do
        share=$(pgrep -nf '/NectarLinkShare.appex/NectarLinkShare') || continue
        {
            echo "== $(date -u +%T) $share"
            footprint "$share" | head -45
        } >>"$out/share-footprint.log" 2>&1 || true
        [ "$share" != "$seen" ] || continue
        seen=$share
        {
            echo "== $(date -u +%T) share sheet $share: what it was started with, and how it has the shared libraries"
            ps eww -o command= -p "$share" | tr ' ' '\n' | grep '^DYLD_' || echo "no DYLD_ settings"
            vmmap "$share" | grep -iE 'shared (cache|region|memory)|dyld_sim_shared' | head -8 || true
            for other in '/SpringBoard.app/SpringBoard' '/NectarLink.app/NectarLink'; do
                pid=$(pgrep -of "$other( |\$)") || continue
                echo "-- $other $pid"
                footprint "$pid" | head -24
            done
        } >>"$out/share-others.log" 2>&1 || true
    done
) &
watcher=$!
trap 'kill "$watcher" 2>/dev/null || true' EXIT

status=0
# Each try is a run of its own: the numbers of all of them count, also after one that failed.
measure() {
    local when=$1 try
    for try in $(seq "${TIMES:-3}"); do
        xcode "share-$when-$try" test-without-building -xctestrun "${runs[0]}" -destination "id=$simulator" \
            "${test_options[@]}" -only-testing:NectarLinkUITests/FilesScreensTests/testTheShareSheetHandsALargeFileToTheApp \
            -resultBundlePath "$out/share-$when-$try.xcresult" || status=1
        echo "$when, try $try, at $(date -u +%T): $(sed -nE 's/.*NL-MEASURED share_extension_(before|peak)_mb ([0-9]+).*/\1 \2 MB/p' \
            "$out/share-$when-$try.log" | paste -sd, -)" | tee -a "$out/share-memory.log" "${GITHUB_STEP_SUMMARY:-/dev/null}"
        echo >>"${GITHUB_STEP_SUMMARY:-/dev/null}"
    done
}
measure first
sleep "${PAUSE:-600}"
measure later
exit $status
