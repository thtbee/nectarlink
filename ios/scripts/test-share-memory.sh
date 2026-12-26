#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
# Measures again and again how much memory the share sheet takes to hand over a large file,
# in the simulator of a downloaded iOS.
#
#   ios/scripts/test-share-memory.sh <Build/Products>
#
# The Mac keeps a store of Apple's libraries that all programs in the simulator share. A few
# minutes after the start its service for simulator systems (simdiskimaged) deletes it, and
# every program started from then on loads them by itself: Apple's Settings took 233 MB instead
# of 95, the share sheet 229 instead of 34. So it's built again when it's gone, and only a try
# counts that had it from beginning to end.
#
# OUT is the folder for the results (default: ios/build), DEVICE and SYSTEM pick the simulator.
# TIMES says how many tries have to count (default: 3).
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

runtime=com.apple.CoreSimulator.SimRuntime.iOS-${SYSTEM//./-}
libraries() { [ -n "$(find /Library/Developer/CoreSimulator/Caches/dyld -path "*/$runtime.*" -name 'dyld_sim_shared_cache_arm64' 2>/dev/null)" ]; }

times=${TIMES:-3}
status=0
counted=0
for try in $(seq $((times * 2 + 1))); do
    [ "$counted" -lt "$times" ] || break
    if ! libraries; then
        echo "$(date -u +%T) the store of libraries is gone: building it" | tee -a "$out/share-memory.log"
        xcrun simctl runtime dyld_shared_cache update "$runtime"
    fi
    passed=true
    xcode "share-$try" test-without-building -xctestrun "${runs[0]}" -destination "id=$simulator" \
        "${test_options[@]}" -only-testing:NectarLinkUITests/FilesScreensTests/testTheShareSheetHandsALargeFileToTheApp \
        -resultBundlePath "$out/share-$try.xcresult" || passed=false
    line="$(date -u +%T) try $try: $(sed -nE 's/.*NL-MEASURED share_extension_(before|peak)_mb ([0-9]+).*/\1 \2 MB/p' "$out/share-$try.log" | paste -sd, -)"
    if libraries; then
        counted=$((counted + 1))
        $passed || status=1
        line+=", passed: $passed"
    else
        line+=", doesn't count: the store of libraries went meanwhile"
    fi
    echo "$line" | tee -a "$out/share-memory.log"
done
{ echo '```'; cat "$out/share-memory.log"; echo '```'; } >>"${GITHUB_STEP_SUMMARY:-/dev/null}"
if [ "$counted" -lt "$times" ]; then
    echo "Only $counted of $times tries had the store of libraries from beginning to end." >&2
    status=1
fi
exit $status
