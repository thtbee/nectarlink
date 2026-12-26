#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
# Runs the screen tests of an app that's already built for testing, all or a share of them.
#
#   ios/scripts/test-screens.sh <Build/Products> [<share>/<shares>]
#
# Each test opens the app anew, so together they take longer than everything else: CI
# spreads them over several Macs. OUT is the folder for the results (default: ios/build).
set -euo pipefail

products=$(cd "${1:?the Build/Products folder of a build for testing}" && pwd)
share=${2:-1/1}
cd "$(dirname "$0")/.."
out=${OUT:-build}
mkdir -p "$out"
rm -rf "${out:?}/ui.xcresult"

tests=()
while IFS= read -r test; do tests+=("-only-testing:$test"); done < <(python3 scripts/share-screen-tests.py "$share")
[ ${#tests[@]} -gt 0 ] || { echo "no screen tests in share $share" >&2; exit 1; }
printf '%s\n' "${tests[@]}"

runs=("$products"/*.xctestrun)
[ -f "${runs[0]}" ] || { echo "no .xctestrun in $products" >&2; exit 1; }

# While a test looks for something, XCTest writes several lines to the app's log for each
# value it reads, and xcodebuild takes them off the console slowly. On a busy Mac the app then
# waits for the console until the test gives up. So the app under test logs nothing here.
plutil -replace NectarLinkUITests.UITargetAppEnvironmentVariables.OS_ACTIVITY_MODE -string disable "${runs[0]}"

# shellcheck source=ios/scripts/simulator.sh
source scripts/simulator.sh
simulator_start
simulator_wait

# Now and then the first look at a screen never gets an answer, on a page that's fine
# otherwise. What the app is doing right then tells whether it hangs or the simulator does.
(
    seen=0
    while sleep 5; do
        now=$(grep -c '(retry 1)' "$out/ui-tests.log" 2>/dev/null) || continue
        [ "$now" -gt "$seen" ] || continue
        seen=$now
        # In the simulator, the app is a program of this Mac.
        app=$(pgrep -nf '/NectarLink.app/NectarLink') || continue
        sample "$app" 3 -file "$out/hang-$now.log" >/dev/null 2>&1 || true
    done
) &
watcher=$!
trap 'kill "$watcher" 2>/dev/null || true' EXIT

began=$out/began
touch "$began"
# An app in the simulator that crashes leaves its report with this Mac's own.
crashed() { find ~/Library/Logs/DiagnosticReports -name 'NectarLink*' ! -name 'NectarLinkUITests*' -newer "$began" 2>/dev/null | grep .; }

status=0
xcode ui-tests test-without-building -xctestrun "${runs[0]}" -destination "id=$simulator" \
    "${test_options[@]}" "${tests[@]}" -resultBundlePath "$out/ui.xcresult" || status=1

# When nothing went wrong but that the simulator lost the app or its iOS, or didn't get going, those tests get one more try:
# see lost-apps.py. It stays visible, here and in the results of both tries. An app that
# crashed wasn't lost.
if [ $status != 0 ] && ! crashed && lost=$(python3 scripts/lost-apps.py "$out/ui-tests.log" "${tests[@]#-only-testing:}"); then
    again=()
    while IFS= read -r test; do
        again+=("-only-testing:$test")
        echo "${GITHUB_ACTIONS:+::warning::}The simulator failed in $test: once more."
    done <<<"$lost"
    rm -rf "${out:?}/ui-again.xcresult"
    # An iOS that was gone is back within a few minutes, with the simulator shut down.
    for _ in {1..30}; do
        [[ $(xcrun simctl list devices available) == *"$simulator"* ]] && break
        sleep 10
    done
    simulator_start
    simulator_wait
    if xcode ui-tests-again test-without-building -xctestrun "${runs[0]}" -destination "id=$simulator" \
        "${test_options[@]}" "${again[@]}" -resultBundlePath "$out/ui-again.xcresult"; then status=0; fi
    export_pictures ui-again
fi
[ -n "${GITHUB_ACTIONS:-}" ] || export_pictures ui # CI does it in a step of its own
if crashed; then
    echo "${GITHUB_ACTIONS:+::error::}NectarLink crashed while its screens were tested." >&2
    status=1
fi
exit $status
